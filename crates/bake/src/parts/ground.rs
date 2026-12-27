//! The parts `heights`, `roads` and `water`.

use arma_terrain::{read_roads, TerrainError};
use arma_terrain_pack::{Heights, Road, RoadClass, Shape, Water, WaterKind};

use super::Built;
use crate::facts::Facts;
use crate::BakeError;

pub fn heights(facts: &Facts<'_>) -> Result<Built<'static>, BakeError> {
    let grid = facts.world.heights();
    let samples = grid.samples().to_vec();
    let heights = Heights::new(grid.cols(), grid.rows(), grid.spacing_m(), samples)?;
    Ok(Built::new(move |file| heights.write(file)))
}

/// The roads of the shapefile, then those of the world file.
pub fn roads(facts: &Facts<'_>) -> Result<Built<'static>, BakeError> {
    let mut unreadable = Vec::new();
    let mut roads = Vec::new();
    if let Some(shape) = &facts.about.roads_shape {
        match read_roads(facts.files, shape, facts.world.size_m()) {
            Err(TerrainError::Unreadable { why, .. }) => unreadable.push((shape.to_string(), why)),
            found => {
                let found = found?;
                roads = found.roads;
                let files = found.unreadable.into_iter();
                unreadable.extend(files.map(|(path, why)| (path.to_string(), why)));
            }
        }
    }
    roads.extend_from_slice(facts.world.roads());
    let rows = roads.into_iter().map(|road| Road {
        shape: Shape::Line(road.line),
        class: match road.class {
            arma_terrain::RoadClass::Main => RoadClass::Main,
            arma_terrain::RoadClass::Track => RoadClass::Track,
            arma_terrain::RoadClass::Path => RoadClass::Path,
        },
        width_m: road.width_m.filter(|w| w.is_finite()).unwrap_or(0.0),
    });
    Ok(Built {
        unreadable,
        ..Built::flat(rows.collect())
    })
}

/// The ponds and rivers. The world file does not say which is which.
pub fn water(facts: &Facts<'_>) -> Built<'static> {
    let rows = facts.world.water().iter().map(|outline| {
        let mut ring = outline.clone();
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        Water {
            shape: Shape::Area(vec![ring]),
            kind: WaterKind::Unknown,
        }
    });
    Built::flat(rows.collect())
}
