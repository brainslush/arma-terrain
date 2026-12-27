//! The part `walls`: each wall as the line through its middle.

use arma_terrain::wall_of;
use arma_terrain_pack::{Object, Shape, Wall, WallKind};

use super::Built;
use crate::facts::{Facts, ModelFacts};
use crate::shape::{length, on_map, Box3};
use crate::BakeError;

/// A model the map hides is a wall when it is at least this long ...
const LONG_M: f32 = 4.0;
/// ... and at least this many times as long as it is wide ...
const SLIM: f32 = 4.0;
/// ... and at most this tall. Lamp posts and piers are long too.
const LOW_M: f32 = 5.0;
/// A shorter line says nothing, and a box with shorter sides is flat.
const MIN_LINE_M: f32 = 0.1;

pub fn walls(facts: &Facts<'_>) -> Result<Built<'static>, BakeError> {
    let models = facts.models()?.iter();
    let walls: Vec<Option<ModelWall>> = models.map(|m| ModelWall::of(m, facts)).collect();
    let mut left_out = 0;
    let mut rows = Vec::new();
    for (number, object) in (0_u32..).zip(facts.objects()?.objects.as_slice()) {
        if let Some(Some(wall)) = walls.get(object.model as usize) {
            match wall.place(number, object) {
                Some(row) => rows.push(row),
                None => left_out += 1,
            }
        }
    }
    let mut built = Built::flat(rows);
    built.left_out += left_out;
    Ok(built)
}

/// What all walls of one model have in common.
struct ModelWall {
    kind: WallKind,
    military: bool,
    bounds: Box3,
}

impl ModelWall {
    fn of(model: &ModelFacts, facts: &Facts<'_>) -> Option<Self> {
        let size = |(min, max): Box3| -> [f32; 3] { std::array::from_fn(|i| max[i] - min[i]) };
        let [x, y, _] = size(model.bounds);
        let bounds = match model.solids_box() {
            Some(solids) if x.max(y) < MIN_LINE_M => solids,
            _ => model.bounds,
        };
        let known = wall_of(&model.path, facts.class_of(&model.path));
        let kind = if let Some(known) = known {
            match known.kind {
                arma_terrain::WallKind::Wall => WallKind::Wall,
                arma_terrain::WallKind::Fence => WallKind::Fence,
                arma_terrain::WallKind::Fortification => WallKind::Fortification,
            }
        } else {
            let [x, y, height] = size(bounds);
            let (long, wide) = (x.max(y), x.min(y));
            match model.map.as_str() {
                "wall" => WallKind::Wall,
                "fence" => WallKind::Fence,
                "hide" if long >= LONG_M && long >= SLIM * wide && height <= LOW_M => {
                    WallKind::Other
                }
                _ => return None,
            }
        };
        Some(Self {
            kind,
            military: known.is_some_and(|k| k.military),
            bounds,
        })
    }

    /// `None` when the line is too short.
    fn place(&self, number: u32, object: &Object) -> Option<Wall> {
        let ([west, south, _], [east, north, _]) = self.bounds;
        let middle = [f32::midpoint(west, east), f32::midpoint(south, north)];
        let line =
            |from: [f32; 2], to: [f32; 2]| [from, to].map(|point| on_map(&object.transform, point));
        let across = line([west, middle[1]], [east, middle[1]]);
        let along = line([middle[0], south], [middle[0], north]);
        let long = |[a, b]: &[[f32; 2]; 2]| length(&[b[0] - a[0], b[1] - a[1]]);
        let (line, width_m) = if long(&across) > long(&along) {
            (across, long(&along))
        } else {
            (along, long(&across))
        };
        (long(&line) >= MIN_LINE_M).then(|| Wall {
            shape: Shape::Line(line.to_vec()),
            object: number,
            kind: self.kind,
            width_m,
            military: self.military,
        })
    }
}
