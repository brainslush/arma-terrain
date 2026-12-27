use std::cell::Cell;
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use arma_terrain::{Bounds, Face, GamePath, Lod, LodKind, Mesh, Model, Selection, TerrainError};
use arma_terrain_bake::{ModelSource, Report};
use arma_terrain_pack::SharedPart;
use arma_terrain_testkit::oprw::Oprw;

use crate::common::Install;

pub type Box3 = ([f32; 3], [f32; 3]);

/// Made-up models, each in a PBO.
#[derive(Default)]
pub struct Shelf {
    models: BTreeMap<String, (PathBuf, Option<Model>)>,
    /// How many models were read.
    pub reads: Cell<usize>,
    /// Whether the disk fails.
    pub fails: Cell<bool>,
}

impl Shelf {
    /// Adds a model; `None` for a damaged one.
    pub fn add(&mut self, path: &str, pbo: PathBuf, model: Option<Model>) {
        self.models.insert(path.to_owned(), (pbo, model));
    }
}

impl Shelf {
    pub fn remove(&mut self, path: &str) {
        self.models.remove(path).unwrap();
    }
}

impl ModelSource for Shelf {
    fn holder(&self, path: &GamePath) -> Result<Option<PathBuf>, TerrainError> {
        Ok(self.models.get(path.as_str()).map(|(pbo, _)| pbo.clone()))
    }

    fn read(&self, path: &GamePath) -> Result<Model, TerrainError> {
        self.reads.set(self.reads.get() + 1);
        if self.fails.get() {
            return Err(TerrainError::Io {
                path: "disk".into(),
                source: io::Error::other("it fails"),
            });
        }
        let (_, model) = self.models.get(path.as_str()).unwrap();
        model.clone().ok_or_else(|| TerrainError::Unreadable {
            what: path.to_string(),
            why: "it is damaged".to_owned(),
        })
    }
}

/// A model with this box, these properties of Geometry, and these solid pieces.
pub fn model(whole: Box3, properties: &[(&str, &str)], pieces: &[Box3]) -> Model {
    let bounds = |(min, max)| Bounds { min, max };
    let own = |(k, v): &(&str, &str)| ((*k).to_owned(), (*v).to_owned());
    let lod = |kind, properties, mesh| Lod {
        kind,
        properties,
        bounds: bounds(whole),
        mesh: Some(mesh),
    };
    let mut mesh = Mesh::default();
    for piece in pieces {
        add_box(&mut mesh, *piece);
    }
    let properties = properties.iter().map(own).collect();
    let lods = vec![
        lod(LodKind::Geometry, properties, Mesh::default()),
        lod(LodKind::ViewGeometry, Vec::new(), mesh),
    ];
    Model::new(bounds(whole), -100.0, lods).unwrap()
}

/// Adds a box of six faces as a component.
fn add_box(mesh: &mut Mesh, (min, max): Box3) {
    let first = u32::try_from(mesh.points.len()).unwrap();
    let first_face = u32::try_from(mesh.faces.len()).unwrap();
    for corner in 0..8 {
        let side = |axis: usize| if corner >> axis & 1 == 0 { min } else { max }[axis];
        mesh.points.push([side(0), side(1), side(2)]);
    }
    let sides = [
        [0, 1, 3, 2],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [0, 2, 6, 4],
        [1, 3, 7, 5],
    ];
    mesh.faces.extend(sides.map(|side| Face {
        points: side.map(|corner| first + corner).to_vec(),
        material: None,
    }));
    mesh.selections.push(Selection {
        name: format!("Component{:02}", mesh.selections.len() + 1),
        points: (first..first + 8).collect(),
        faces: (first_face..first_face + 6).collect(),
    });
}

/// An install whose models are on a shelf, all in `game/models.pbo`.
pub struct Scene {
    pub install: Install,
    pub shelf: Shelf,
}

impl Scene {
    /// The world gets the names of the models, so an object names its model by the place here.
    pub fn new(mut world: Oprw, models: Vec<(&'static str, Model)>) -> Self {
        world.models = models.iter().map(|(name, _)| *name).collect();
        let install = Install::new(&world, Vec::new());
        install.put("game/models.pbo", "m", &[("x", b"")]);
        let mut shelf = Shelf::default();
        for (name, model) in models {
            shelf.add(name, install.path("game/models.pbo"), Some(model));
        }
        Self { install, shelf }
    }

    pub fn bake(&self, parts: &[SharedPart]) -> Report {
        self.install
            .bake_from(&["game"], &self.shelf, parts)
            .unwrap()
    }
}
