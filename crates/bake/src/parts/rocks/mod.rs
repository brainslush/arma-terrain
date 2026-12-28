//! The parts `rocks` and `rock_areas`.

mod areas;
mod cut;
mod outline;

use std::collections::{BTreeMap, BTreeSet};

use arma_terrain_pack::{Object, ObjectClass, Rock, Shape, Solid};

use self::cut::{cut, Ground, Ring};
use self::outline::{near, outlines, sides, Outline, Part, GAP_M};
use super::Built;
use crate::facts::Facts;
use crate::BakeError;
pub use areas::areas;

/// How far above the ground a rock is cut: what a kneeling soldier can hide behind.
const KNEELING_M: f32 = 1.0;
/// How far above the ground a rock is cut that is lower than that.
const LOW_M: f32 = 0.25;
/// A solid piece whose cut is narrower than this both ways does not count, in metres.
const THIN_M: f64 = 0.4;
/// No real rock is wider. One that is comes from a damaged file, and cutting it would take hours.
const WIDEST_M: f32 = 1000.0;
/// Far beyond any map, in metres from its south-west corner.
const FARTHEST_M: f32 = 1e6;

pub fn rocks(facts: &Facts<'_>) -> Result<Built<'static>, BakeError> {
    let models = facts.models()?;
    let ground = Ground::new(facts.world.heights());
    let mut rocks = Vec::new();
    let mut left_out = 0;
    for (number, object) in (0..).zip(facts.objects()?.objects.as_slice()) {
        let Some(model) = models.get(object.model as usize) else {
            continue;
        };
        if model.class != ObjectClass::Rock || object.under_water() {
            continue;
        }
        let is_far = |i: usize| object.min[i] < -FARTHEST_M || object.max[i] > FARTHEST_M;
        if (0..2).any(|i| object.max[i] - object.min[i] > WIDEST_M || is_far(i)) {
            left_out += 1;
            continue;
        }
        rocks.push((number, object, &model.solids));
    }
    let mut found = Vec::new();
    let mut covered = BTreeSet::new();
    let mut too_thin = BTreeSet::new();
    for cut_m in [KNEELING_M, LOW_M] {
        // A rock without an outline at the first height gets another try at the second.
        let open = rocks.iter().filter(|rock| !covered.contains(&rock.0));
        let cuts =
            open.map(|(number, object, solids)| parts(*number, object, solids, &ground, cut_m));
        let cuts = cuts.filter(|parts| !parts.is_empty()).collect();
        for formation in formations(cuts) {
            let Some(outlines) = outlines(&formation) else {
                too_thin.extend(formation.iter().map(|part| part.object));
                continue;
            };
            for outline in outlines {
                covered.extend(&outline.rocks);
                found.push((outline, cut_m));
            }
        }
    }
    left_out += too_thin.difference(&covered).count();
    let rows = without_nested(found)
        .into_iter()
        .map(|(outline, cut_m)| Rock {
            shape: Shape::Area(vec![outline.ring]),
            rocks: u32::try_from(outline.rocks.len()).unwrap_or(u32::MAX),
            cut_m,
            edges: outline.edges,
        });
    let built = Built::flat(rows.collect());
    Ok(Built {
        left_out: built.left_out + left_out,
        ..built
    })
}

/// The parts of the cut through a rock, without its thin pieces.
fn parts(
    number: u32,
    object: &Object,
    solids: &[Solid],
    ground: &Ground<'_>,
    above: f32,
) -> Vec<Part> {
    let pieces = solids
        .iter()
        .map(|solid| cut(solid, &object.transform, ground, above.into()));
    let pieces = pieces.filter(|rings| {
        let [west, south, east, north] = sides(rings.iter().flatten());
        east - west >= THIN_M || north - south >= THIN_M
    });
    let part = |ring: Ring| Part {
        object: number,
        ring,
    };
    pieces.flatten().map(part).collect()
}

/// The parts of all rocks, those of neighbours together.
fn formations(rocks: Vec<Vec<Part>>) -> Vec<Vec<Part>> {
    fn first(of: &mut [usize], mut rock: usize) -> usize {
        while of[rock] != rock {
            of[rock] = of[of[rock]];
            rock = of[rock];
        }
        rock
    }
    let boxes = rocks.iter().map(|r| sides(r.iter().flat_map(|p| &p.ring)));
    // The rock each one is together with; the first of a formation points at itself.
    let mut of: Vec<usize> = (0..rocks.len()).collect();
    for (a, b) in near(&boxes.collect::<Vec<_>>(), GAP_M) {
        let (a, b) = (first(&mut of, a), first(&mut of, b));
        of[a.max(b)] = a.min(b);
    }
    let mut formations: BTreeMap<usize, Vec<Part>> = BTreeMap::new();
    for (i, parts) in rocks.into_iter().enumerate() {
        let formation = formations.entry(first(&mut of, i)).or_default();
        formation.extend(parts);
    }
    let mut formations: Vec<Vec<Part>> = formations.into_values().collect();
    for formation in &mut formations {
        // By place, so that the outline does not depend on the order in the world file.
        formation.sort_by(|a, b| {
            let points = a.ring.as_flattened().iter().zip(b.ring.as_flattened());
            let place = points.map(|(a, b)| a.total_cmp(b)).find(|o| o.is_ne());
            place.unwrap_or_else(|| (a.ring.len(), a.object).cmp(&(b.ring.len(), b.object)))
        });
    }
    formations
}

/// The outlines with the height of their cut, without those inside another one.
///
/// The rocks of one that is left out count for the outer one, but for low rocks round which there
/// is a higher one. A higher rock on a low one keeps its outline.
fn without_nested(mut outlines: Vec<(Outline, f32)>) -> Vec<(Outline, f32)> {
    let boxes: Vec<[f64; 4]> = outlines.iter().map(|(o, _)| sides(&o.ring)).collect();
    let size = |i: usize| (boxes[i][2] - boxes[i][0]) * (boxes[i][3] - boxes[i][1]);
    let mut outer: Vec<Option<usize>> = vec![None; outlines.len()];
    for (a, b) in near(&boxes, GAP_M) {
        for (inner, other) in [(a, b), (b, a)] {
            let as_high = outlines[inner].1 <= outlines[other].1;
            let larger = outer[inner].map_or(size(inner), size) < size(other);
            if as_high && larger && outlines[inner].0.is_inside(&outlines[other].0) {
                outer[inner] = Some(other);
            }
        }
    }
    for (inner, outer) in outer.iter().enumerate() {
        if let Some(outer) = outer.filter(|&o| outlines[o].1 <= outlines[inner].1) {
            let rocks = std::mem::take(&mut outlines[inner].0.rocks);
            outlines[outer].0.rocks.extend(rocks);
        }
    }
    let mut outer = outer.into_iter();
    outlines.retain(|_| outer.next() == Some(None));
    outlines
}
