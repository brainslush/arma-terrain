//! The part `rock_areas`: the large outlines of the part `rocks`, simplified.

use arma_terrain_pack::{Rock, RockArea, Shape};

use super::outline::{area, sides, simplified};
use super::KNEELING_M;
use crate::parts::Built;

/// The longer side of the box round the smallest one, in metres.
const LARGE_M: f64 = 5.0;
/// How far an area may be off after leaving out points, in metres.
const TOLERANCE_M: f64 = 0.5;
/// The part of its size by which it may change.
const CHANGE: f64 = 0.1;

pub fn areas(rocks: &[Rock]) -> Built<'static> {
    // Low rocks are cut lower.
    let high = rocks.iter().filter(|rock| rock.cut_m >= KNEELING_M);
    let areas = high.filter_map(|rock| {
        let Shape::Area(rings) = &rock.shape else {
            return None;
        };
        let ring = rings.first()?;
        let [west, south, east, north] = sides(ring);
        if (east - west).max(north - south) < LARGE_M {
            return None;
        }
        // Numbers near 0 are the most exact.
        let local = ring.iter().map(|p| p.map(f64::from));
        let local = local.map(|[x, y]| [x - west, y - south]).collect();
        let size = area(ring);
        let fits = |simple: &[[f32; 2]]| (area(simple) - size).abs() <= CHANGE * size;
        let ring = simplified(local, [west, south], TOLERANCE_M, fits);
        Some(RockArea {
            shape: Shape::Area(vec![ring]),
            rocks: rock.rocks,
        })
    });
    Built::flat(areas.collect())
}
