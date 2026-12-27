//! Reads the facts of an Arma 3 terrain from the game's own files.
//!
//! Nothing here writes to disk. Axes are x east, y north, z up for a terrain, and right,
//! forward, up for a model; the game's files put the height second.

mod config;
mod error;
mod files;
mod model;
mod path;
mod picture;
mod roads;
mod world;

pub use config::{
    Airfield, BuildingClass, BuildingClasses, Class, ClassParent, GameConfig, MapIcon, NamedPlace,
    Value, WorldConfig,
};
pub use error::TerrainError;
pub use files::{GameFile, GameFiles, Skipped};
pub use model::{
    bridge_of, wall_of, Bounds, BridgeKind, BuildingFacts, BuildingKind, Face, Lod, LodKind,
    Material, Mesh, Model, ObjectClass, Selection, SolidPiece, WallFacts, WallKind,
};
pub use path::GamePath;
pub use picture::Picture;
pub use roads::{read_roads, road_files, FoundRoads, Road, RoadClass};
pub use world::{ForestCell, ForestGrid, HeightGrid, PlacedObject, Placement, Surfaces, World};
