//! What a caller asks for and gets back.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use arma_terrain::{GameFiles, GamePath, Model, Skipped, TerrainError};
use arma_terrain_pack::{Gap, SharedPart, Terrain};

/// The parts [`bake`](crate::bake) can build, each after those it is made from.
pub const PARTS: [SharedPart; 13] = [
    SharedPart::Heights,
    SharedPart::Models,
    SharedPart::ModelSolids,
    SharedPart::Objects,
    SharedPart::Buildings,
    SharedPart::Roads,
    SharedPart::Forest,
    SharedPart::Water,
    SharedPart::Places,
    SharedPart::Walls,
    SharedPart::Icons,
    SharedPart::Rocks,
    SharedPart::RockAreas,
];

/// Where models come from: the game's files, or something else in a test.
pub trait ModelSource {
    /// The PBO that holds a model, one of [`GameFiles::pbos`]; `None` when none does.
    ///
    /// # Errors
    ///
    /// [`TerrainError`] when a PBO cannot be read.
    fn holder(&self, path: &GamePath) -> Result<Option<PathBuf>, TerrainError>;

    /// Reads a model.
    ///
    /// # Errors
    ///
    /// [`TerrainError::Missing`] when there is none, [`TerrainError::Unreadable`] when it is
    /// damaged, [`TerrainError::Io`] when a PBO cannot be read.
    fn read(&self, path: &GamePath) -> Result<Model, TerrainError>;
}

impl ModelSource for GameFiles {
    fn holder(&self, path: &GamePath) -> Result<Option<PathBuf>, TerrainError> {
        Ok(Self::holder(self, path)?.map(Path::to_owned))
    }

    fn read(&self, path: &GamePath) -> Result<Model, TerrainError> {
        Model::read(self, path)
    }
}

/// What to bake, from what, and where to.
#[derive(Clone, Copy)]
pub struct Request<'a> {
    /// The game's files, with those of the mods.
    pub files: &'a GameFiles,
    /// Where the models come from, mostly `files` too.
    pub models: &'a dyn ModelSource,
    /// The name of the world in the config, in any case.
    pub world: &'a str,
    /// The folder that holds the packs of all terrains.
    pub packs: &'a Path,
    /// The wanted parts, see [`PARTS`]. Those they are made from are built too.
    pub parts: &'a [SharedPart],
    /// The calling tool with its version, for the pack's index.
    pub tool: &'a str,
}

impl std::fmt::Debug for Request<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Request")
            .field("world", &self.world)
            .field("packs", &self.packs)
            .field("parts", &self.parts)
            .field("tool", &self.tool)
            .finish_non_exhaustive()
    }
}

/// How far a bake is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The part is being built.
    Building(SharedPart),
    /// The part is built and in the pack.
    Built(SharedPart),
    /// The part was there and is still right.
    Kept(SharedPart),
}

/// What a bake did.
#[derive(Debug, Clone)]
pub struct Report {
    /// The pack's folder.
    pub folder: PathBuf,
    /// The terrain.
    pub terrain: Terrain,
    /// The parts that were built.
    pub built: Vec<SharedPart>,
    /// The parts that were there and are still right.
    pub kept: Vec<SharedPart>,
    /// The files of the game that the pack's parts need and lack, by path.
    pub gaps: Vec<Gap>,
    /// Why files could not be read, by path; only for the parts built now.
    pub unreadable: BTreeMap<String, String>,
    /// How many rows of each built part were left out because they have no valid shape.
    pub left_out: BTreeMap<String, usize>,
    /// The world file does not say where forest is, so the part built is empty.
    pub no_forest_grid: bool,
    /// The PBOs that could not be read, or whose config or texts could not.
    pub skipped: Vec<Skipped>,
}
