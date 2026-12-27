//! Models (P3D) and what can be worked out from them.

mod barrier;
mod building;
mod class;
mod parse;
mod solid;

pub use barrier::{bridge_of, wall_of, BridgeKind, WallFacts, WallKind};
pub use building::{BuildingFacts, BuildingKind};
pub use class::ObjectClass;
pub use solid::SolidPiece;

use crate::{GameFiles, GamePath, TerrainError};

/// What a level of detail (LOD) of a model is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LodKind {
    /// What objects collide with.
    Geometry,
    /// What blocks sight.
    ViewGeometry,
    /// What stops bullets.
    FireGeometry,
    /// What people can walk on.
    Roadway,
    /// Where soldiers of the computer walk and stand.
    Paths,
    /// Any other, mostly those that are drawn.
    Other,
}

/// A face of a mesh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    /// Its corners in order, as places in [`Mesh::points`].
    pub points: Vec<u32>,
    /// Its material, as a place in [`Mesh::materials`].
    pub material: Option<u32>,
}

/// A material of a mesh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Material {
    /// The path of the material, or empty.
    pub path: String,
    /// The path of the surface it names, or empty.
    pub surface: String,
}

/// A named part of a mesh, such as a door.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The name as the model spells it.
    pub name: String,
    /// Places in [`Mesh::points`].
    pub points: Vec<u32>,
    /// Places in [`Mesh::faces`].
    pub faces: Vec<u32>,
}

/// A box along the axes, from the model's own origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// The lowest right, forward and up.
    pub min: [f32; 3],
    /// The highest right, forward and up.
    pub max: [f32; 3],
}

/// The shape of a LOD.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    /// Points as right, forward, up from the model's origin.
    pub points: Vec<[f32; 3]>,
    /// The faces between them.
    pub faces: Vec<Face>,
    /// The materials of the faces.
    pub materials: Vec<Material>,
    /// The named parts.
    pub selections: Vec<Selection>,
}

/// One level of detail (LOD) of a model.
#[derive(Debug, Clone, PartialEq)]
pub struct Lod {
    /// What it is for.
    pub kind: LodKind,
    /// Its named properties: name and value.
    pub properties: Vec<(String, String)>,
    /// The box around it.
    pub bounds: Bounds,
    /// Its shape; not kept for [`LodKind::Other`].
    pub mesh: Option<Mesh>,
}

impl Lod {
    /// The value of the first property of this name, in any case.
    fn property(&self, name: &str) -> Option<&str> {
        let mut properties = self.properties.iter();
        properties
            .find(|(k, _)| k.trim().eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim())
    }
}

/// The contents of a model.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    bounds: Bounds,
    view_density: f32,
    lods: Vec<Lod>,
}

impl Model {
    /// Puts a model together.
    ///
    /// # Errors
    ///
    /// [`TerrainError::Unreadable`] when a face or a selection names a point, a face or a
    /// material that is not there.
    pub fn new(bounds: Bounds, view_density: f32, lods: Vec<Lod>) -> Result<Self, TerrainError> {
        for mesh in lods.iter().filter_map(|l| l.mesh.as_ref()) {
            check(mesh).map_err(|why| TerrainError::unreadable("model", why))?;
        }
        Ok(Self {
            bounds,
            view_density,
            lods,
        })
    }

    /// Reads a binarised model, as the game loads it.
    ///
    /// # Errors
    ///
    /// [`TerrainError::Unreadable`] when it is damaged or not binarised.
    pub fn parse(bytes: &[u8]) -> Result<Self, TerrainError> {
        parse::model("model", bytes)
    }

    /// Reads the model at `path` of the game.
    ///
    /// # Errors
    ///
    /// [`TerrainError::Missing`] when no PBO holds it, else as for [`Model::parse`] and
    /// [`GameFiles::read`].
    pub fn read(files: &GameFiles, path: &GamePath) -> Result<Self, TerrainError> {
        parse::model(path.as_str(), &files.need(path)?)
    }

    /// The box around the whole model.
    #[must_use]
    pub const fn bounds(&self) -> &Bounds {
        &self.bounds
    }

    /// How much the model hides per metre of sight, as the file stores it: below 0, and -100
    /// for what is no plant.
    #[must_use]
    pub const fn view_density(&self) -> f32 {
        self.view_density
    }

    /// All LODs in the order of the file.
    #[must_use]
    pub fn lods(&self) -> &[Lod] {
        &self.lods
    }

    /// The first LOD of a kind.
    #[must_use]
    pub fn lod(&self, kind: LodKind) -> Option<&Lod> {
        self.lods.iter().find(|l| l.kind == kind)
    }

    /// What the game's map draws for the model: its property `map` in lower case, from
    /// Geometry, else from the first LOD that has one.
    #[must_use]
    pub fn map(&self) -> Option<String> {
        let map = |lod: &Lod| {
            let map = lod.property("map").filter(|m| !m.is_empty());
            map.map(str::to_lowercase)
        };
        self.lod(LodKind::Geometry)
            .and_then(map)
            .or_else(|| self.lods.iter().find_map(map))
    }
}

/// Whether everything a mesh names is there.
fn check(mesh: &Mesh) -> Result<(), &'static str> {
    let within = |places: &[u32], len: usize| places.iter().all(|&p| (p as usize) < len);
    let points = mesh.points.len();
    for face in &mesh.faces {
        if !within(&face.points, points) {
            return Err("a face has a point that is not there");
        }
        if !within(face.material.as_slice(), mesh.materials.len()) {
            return Err("a face has a material that is not there");
        }
    }
    for selection in &mesh.selections {
        if !within(&selection.points, points) || !within(&selection.faces, mesh.faces.len()) {
            return Err("a selection has a point or face that is not there");
        }
    }
    Ok(())
}
