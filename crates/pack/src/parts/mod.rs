//! The shared parts.

pub(crate) mod flat;
pub(crate) mod heights;
pub(crate) mod icons;
pub(crate) mod models;
pub(crate) mod objects;

use crate::id::PartKey;
use crate::table::PartId;

/// A part that this format defines, in the version this crate reads and writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SharedPart {
    /// The height grid.
    Heights,
    /// The models used on the terrain.
    Models,
    /// The solid pieces of the models.
    ModelSolids,
    /// The placed objects.
    Objects,
    /// The footprints of the buildings.
    Buildings,
    /// The roads.
    Roads,
    /// How dense the forest is, cell by cell.
    Forest,
    /// The ponds and rivers.
    Water,
    /// Named places, map icons, runways, taxi routes and bridges.
    Places,
    /// The walls and fences.
    Walls,
    /// The outlines of the rocks.
    Rocks,
    /// The large rock formations as simple areas.
    RockAreas,
    /// The pictures of the map icons.
    Icons,
}

impl SharedPart {
    /// All shared parts, each after the parts it is made from.
    pub const ALL: [Self; 13] = [
        Self::Heights,
        Self::Models,
        Self::ModelSolids,
        Self::Objects,
        Self::Buildings,
        Self::Roads,
        Self::Forest,
        Self::Water,
        Self::Places,
        Self::Walls,
        Self::Rocks,
        Self::RockAreas,
        Self::Icons,
    ];

    /// The part's name and version, to look it up in a pack or add it.
    #[must_use]
    pub fn key(self) -> PartKey {
        PartKey::shared(self.id())
    }

    const fn id(self) -> PartId {
        match self {
            Self::Heights => heights::PART,
            Self::Models => models::MODELS,
            Self::ModelSolids => models::SOLIDS,
            Self::Objects => objects::PART,
            Self::Buildings => flat::part::<flat::Building>(),
            Self::Roads => flat::part::<flat::Road>(),
            Self::Forest => flat::part::<flat::Forest>(),
            Self::Water => flat::part::<flat::Water>(),
            Self::Places => flat::part::<flat::Place>(),
            Self::Walls => flat::part::<flat::Wall>(),
            Self::Rocks => flat::part::<flat::Rock>(),
            Self::RockAreas => flat::part::<flat::RockArea>(),
            Self::Icons => icons::PART,
        }
    }
}
