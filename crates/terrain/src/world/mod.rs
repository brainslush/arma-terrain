//! The world file (WRP): heights, objects, roads, water and forest.

mod forest;
mod surface;

use std::io::Cursor;

use arma_file_formats::real_virtuality::types::{TransformMatrix, XYZTriplet};
use arma_file_formats::real_virtuality::wrp::{MapData, MapInfo, RoadNet, OPRW};

pub use forest::{ForestCell, ForestGrid};
use surface::Ground;
pub use surface::Surfaces;

use crate::error::guarded;
use crate::{GameFiles, GamePath, Road, RoadClass, TerrainError};

/// The most cells along one side, far more than any known world has.
const MAX_SIDE: u32 = 16_384;

/// The heights of a world, on a square grid from its south-west corner.
#[derive(Debug, Clone, PartialEq)]
pub struct HeightGrid {
    cols: u32,
    rows: u32,
    spacing_m: f32,
    samples: Vec<f32>,
}

impl HeightGrid {
    /// How many samples lie in a row, from west to east.
    #[must_use]
    pub const fn cols(&self) -> u32 {
        self.cols
    }

    /// How many rows there are, from south to north.
    #[must_use]
    pub const fn rows(&self) -> u32 {
        self.rows
    }

    /// Metres between two samples.
    #[must_use]
    pub const fn spacing_m(&self) -> f32 {
        self.spacing_m
    }

    /// The heights in metres above the sea, row by row from the south.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }
}

/// Where a model stands and how it is turned and scaled.
///
/// A point of the model lies at `origin + x * right + y * forward + z * up`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// The model's axis to its right; its length is the scale.
    pub right: [f32; 3],
    /// The model's axis to its front.
    pub forward: [f32; 3],
    /// The model's axis upwards.
    pub up: [f32; 3],
    /// The place of the model's origin.
    pub origin: [f32; 3],
}

impl Placement {
    /// From the rows of the game's matrix: the axes to the right, up and to the front, and the
    /// origin.
    const fn new(rows: &TransformMatrix) -> Self {
        let TransformMatrix(right, up, forward, origin) = rows;
        Self {
            right: height_last(right),
            forward: height_last(forward),
            up: height_last(up),
            origin: height_last(origin),
        }
    }
}

/// An object placed in the world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedObject {
    /// Its number, the same each time the world is loaded.
    pub id: u32,
    /// Its model, as a place in [`World::models`].
    pub model: Option<u32>,
    /// Where it stands.
    pub placement: Placement,
}

/// The contents of a world file.
#[derive(Debug, Clone, PartialEq)]
pub struct World {
    size_m: f32,
    cell_m: f32,
    heights: HeightGrid,
    models: Vec<GamePath>,
    objects: Vec<PlacedObject>,
    roads: Vec<Road>,
    water: Vec<Vec<[f32; 2]>>,
    forest: Option<ForestGrid>,
    ground: Option<Ground>,
}

impl World {
    /// Reads a binarised world file, as the game loads it.
    ///
    /// # Errors
    ///
    /// [`TerrainError::Unreadable`] when it is damaged, of an unknown kind or not binarised.
    pub fn parse(bytes: &[u8]) -> Result<Self, TerrainError> {
        Self::parse_named("world file", bytes)
    }

    /// Reads the world file at `path` of the game, see [`World::parse`].
    ///
    /// # Errors
    ///
    /// [`TerrainError::Missing`] when no PBO holds it, else as for [`World::parse`] and
    /// [`GameFiles::read`].
    pub fn read(files: &GameFiles, path: &GamePath) -> Result<Self, TerrainError> {
        Self::parse_named(path.as_str(), &files.need(path)?)
    }

    fn parse_named(name: &str, bytes: &[u8]) -> Result<Self, TerrainError> {
        let grid = Grid::parse(bytes).map_err(|why| TerrainError::unreadable(name, why))?;
        let mut file = guarded(name, || OPRW::from_read(&mut Cursor::new(bytes)))?;
        let forest = forest::grid(&file, &grid);
        let ground = Ground::new(&mut file, &grid);

        let mut models = Vec::new();
        // Where each path of the file went; those that are no paths are left out.
        let mut places = Vec::with_capacity(file.models.len());
        for path in &file.models {
            places.push(GamePath::new(&path.to_string()).ok().and_then(|path| {
                models.push(path);
                u32::try_from(models.len() - 1).ok()
            }));
        }
        let objects = file.objects.iter().map(|object| PlacedObject {
            id: object.object_id,
            model: usize::try_from(object.model_index)
                .ok()
                .and_then(|i| *places.get(i)?),
            placement: Placement::new(&object.transform_matrx),
        });
        Ok(Self {
            size_m: grid.size_m(),
            cell_m: grid.cell_m,
            objects: objects.collect(),
            models,
            roads: file.road_net.iter().flat_map(roads).collect(),
            water: file.map_infos.iter().filter_map(water).collect(),
            forest,
            ground,
            heights: HeightGrid {
                cols: grid.samples[0],
                rows: grid.samples[1],
                spacing_m: grid.spacing_m(),
                samples: file.elevation,
            },
        })
    }

    /// The width of the world in metres.
    #[must_use]
    pub const fn size_m(&self) -> f32 {
        self.size_m
    }

    /// The width of a texture cell in metres. The cells of the forest grid are as wide.
    #[must_use]
    pub const fn cell_m(&self) -> f32 {
        self.cell_m
    }

    /// The heights of the ground.
    #[must_use]
    pub const fn heights(&self) -> &HeightGrid {
        &self.heights
    }

    /// The models the objects use.
    #[must_use]
    pub fn models(&self) -> &[GamePath] {
        &self.models
    }

    /// All placed objects, in the order of the file.
    #[must_use]
    pub fn objects(&self) -> &[PlacedObject] {
        &self.objects
    }

    /// The roads built from models. Most worlds have theirs in a shapefile instead, see
    /// [`read_roads`](crate::read_roads).
    #[must_use]
    pub fn roads(&self) -> &[Road] {
        &self.roads
    }

    /// The outlines of ponds and rivers; the file does not say which is which.
    #[must_use]
    pub fn water(&self) -> &[Vec<[f32; 2]>] {
        &self.water
    }

    /// Where the map shows forest; `None` when the file does not say it.
    #[must_use]
    pub const fn forest(&self) -> Option<&ForestGrid> {
        self.forest.as_ref()
    }
}

/// The sizes at the start of the file.
struct Grid {
    /// Texture cells from west to east and from south to north.
    layers: [u32; 2],
    /// Height samples likewise.
    samples: [u32; 2],
    /// The width of a texture cell.
    cell_m: f32,
}

impl Grid {
    /// Reads the sizes on their own: the parser makes room for as much as they say.
    fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        let int = |at: usize| {
            let bytes = bytes.get(at..).and_then(<[u8]>::first_chunk).copied();
            bytes.map(u32::from_le_bytes).ok_or("it is cut short")
        };
        match bytes.get(..4) {
            Some(b"OPRW") => {}
            Some(b"8WVR") => return Err("it is not binarised (8WVR), as the game needs it"),
            _ => return Err("it is no world file of the game"),
        }
        // Newer files have the number of the game's application here.
        let at = match int(4)? {
            0..12 => return Err("it is too old to have a size"),
            12..25 => 8,
            _ => 12,
        };
        let grid = Self {
            layers: [int(at)?, int(at + 4)?],
            samples: [int(at + 8)?, int(at + 12)?],
            cell_m: f32::from_bits(int(at + 16)?),
        };
        let sides = [grid.layers, grid.samples];
        let fits = sides
            .as_flattened()
            .iter()
            .all(|n| (1..=MAX_SIDE).contains(n));
        if !fits || !grid.cell_m.is_normal() || grid.cell_m < 0.0 {
            return Err("its size is impossible");
        }
        Ok(grid)
    }

    fn size_m(&self) -> f32 {
        side(self.layers[0]) * self.cell_m
    }

    /// Metres between two heights. The width of a texture cell is not it.
    fn spacing_m(&self) -> f32 {
        self.size_m() / side(self.samples[0])
    }
}

#[expect(clippy::cast_precision_loss, reason = "at most MAX_SIDE")]
const fn side(cells: u32) -> f32 {
    cells as f32
}

/// The one place where the game's order x, height, y ends.
const fn height_last(v: &XYZTriplet) -> [f32; 3] {
    [v.x, v.z, v.y]
}

fn roads(net: &RoadNet) -> impl Iterator<Item = Road> + '_ {
    let parts = net.road_parts.iter().filter(|p| p.positions.len() >= 2);
    parts.map(|part| {
        let model = part.p3d_path.as_ref().map(ToString::to_string);
        Road {
            class: model.map_or(RoadClass::Main, |m| RoadClass::of_model(&m)),
            width_m: None,
            line: part.positions.iter().map(|p| [p.x, p.z]).collect(),
        }
    })
}

fn water(entry: &MapInfo) -> Option<Vec<[f32; 2]>> {
    match &entry.data {
        MapData::MapTypeRiver { polygon, .. } if polygon.len() >= 3 => {
            Some(polygon.iter().map(|p| [p.x, p.y]).collect())
        }
        _ => None,
    }
}
