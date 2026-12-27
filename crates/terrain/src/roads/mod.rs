//! Roads from the shapefile a world's config names.

mod library;
mod shapefile;

use std::collections::HashMap;

use crate::{GameFiles, GamePath, TerrainError};

/// Where the terrain tools put the western edge of a world, unless its author moved it.
const SHIFT_M: f64 = 200_000.0;
/// How far a road may end outside the world.
const SLACK_M: f64 = 100.0;

/// What a road is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoadClass {
    /// A paved road, or one of unknown kind.
    Main,
    /// An unpaved track.
    Track,
    /// A foot path.
    Path,
}

impl RoadClass {
    /// The class of a piece of road, from the file name of its model. Folders do not count:
    /// `roads_f\\path` holds other roads too.
    pub(crate) fn of_model(model: &str) -> Self {
        let model = model.to_lowercase();
        let name = model.rsplit(['\\', '/']).next().unwrap_or(&model);
        let has = |words: [&str; 2]| words.iter().any(|w| name.contains(w));
        if has(["path", "trail"]) {
            Self::Path
        } else if has(["track", "dirt"]) {
            Self::Track
        } else {
            Self::Main
        }
    }
}

/// The centre line of a road.
#[derive(Debug, Clone, PartialEq)]
pub struct Road {
    /// What it is for.
    pub class: RoadClass,
    /// The width, where the game says it.
    pub width_m: Option<f32>,
    /// At least two points: x, y.
    pub line: Vec<[f32; 2]>,
}

/// Reads the roads of a world from the shapefile `shape`.
///
/// The `.dbf` and the `roadslib.cfg` beside it give class and width; without them every road
/// is a main road of unknown width. There are no roads when there is no such shapefile.
/// `world_m` is the width of the world.
///
/// # Errors
///
/// [`TerrainError::Unreadable`] when a file is damaged or a road lies outside the world, and
/// [`TerrainError::Io`] when a PBO cannot be read.
pub fn read_roads(
    files: &GameFiles,
    shape: &GamePath,
    world_m: f32,
) -> Result<Vec<Road>, TerrainError> {
    let Some(file) = files.read(shape)? else {
        return Ok(Vec::new());
    };
    let records =
        shapefile::lines(&file.bytes).map_err(|why| TerrainError::unreadable(shape, why))?;
    let stem = shape.as_str().trim_end_matches(".shp");
    let table = GamePath::new(&format!("{stem}.dbf"))?;
    let ids = match files.read(&table)? {
        Some(file) => shapefile::column(&file.bytes, "ID")
            .map_err(|why| TerrainError::unreadable(&table, why))?,
        None => None,
    };
    let folder = stem.rsplit_once('\\').map_or("", |(folder, _)| folder);
    let types = files
        .read(&GamePath::new(&format!("{folder}\\roadslib.cfg"))?)?
        .map_or_else(HashMap::new, |file| {
            library::types(&String::from_utf8_lossy(&file.bytes).to_lowercase())
        });

    let shift = shift(&records, f64::from(world_m)).ok_or_else(|| {
        TerrainError::unreadable(shape, format!("a road lies outside the {world_m} m world"))
    })?;
    let mut roads = Vec::new();
    for (row, parts) in records.into_iter().enumerate() {
        let id = match &ids {
            None => None,
            // Rows that are deleted or not there.
            Some(ids) => match ids.get(row) {
                Some(Some(id)) => id.parse().ok(),
                _ => continue,
            },
        };
        let kind = id.and_then(|id: u32| types.get(&id)).copied();
        let (class, width_m) = kind.unwrap_or((RoadClass::Main, None));
        for part in parts.into_iter().filter(|p| p.len() >= 2) {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "inside the world, where single precision is enough"
            )]
            let line = part
                .into_iter()
                .map(|[x, y]| [(x - shift) as f32, y as f32])
                .collect();
            roads.push(Road {
                class,
                width_m,
                line,
            });
        }
    }
    Ok(roads)
}

/// How far east of the world the roads were drawn; `None` when they do not fit it.
fn shift(records: &[Vec<shapefile::Part>], world_m: f64) -> Option<f64> {
    let inside = |v: f64| (-SLACK_M..=world_m + SLACK_M).contains(&v);
    [0.0, SHIFT_M].into_iter().find(|shift| {
        let mut points = records.iter().flatten().flatten();
        points.all(|[x, y]| inside(x - shift) && inside(*y))
    })
}
