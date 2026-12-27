//! Map packs: one Arma 3 terrain as a folder of parts that several tools share.

mod error;
mod extend;
mod id;
mod index;
mod pack;
mod parts;
mod shape;
mod table;

pub use error::PackError;
pub use extend::{Extender, Origin};
pub use id::{pbo_checksum, Checksum, Digest, PartKey, SourceName, TerrainName};
pub use index::{Gap, GapReason, Inputs, PackIndex, PartEntry, Terrain, FORMAT};
pub use pack::{copy, verify, Pack};
pub use parts::flat::{
    Building, BuildingKind, FlatPart, Forest, ForestDensity, Place, PlaceKind, Road, RoadClass,
    Rock, Wall, WallKind, Water, WaterKind,
};
pub use parts::heights::{HeightWindow, Heights};
pub use parts::icons::{read_icons, write_icons, Icon};
pub use parts::models::{
    read_models, read_solids, write_models, write_solids, Model, ObjectClass, Solid,
};
pub use parts::objects::{Object, Objects, Transform};
pub use parts::SharedPart;
pub use shape::Shape;
pub use table::Area;
