use std::path::{Path, PathBuf};

use arma_terrain::GameFiles;
use arma_terrain_bake::{bake, BakeError, ModelSource, Report, Request};
use arma_terrain_pack::{FlatPart, Gap, GapReason, Pack, SharedPart};
use arma_terrain_testkit::oprw::{Matrix, Oprw};
use arma_terrain_testkit::pbo::put;
use arma_terrain_testkit::rap::Rap::{Class, Set};
use arma_terrain_testkit::rap::Val::T;
use arma_terrain_testkit::rap::{rap, Rap};
use tempfile::TempDir;

/// A made-up install: folders of PBOs, and beside them the folder of the packs.
pub struct Install(TempDir);

impl Install {
    /// The world `Isle` in `game/world.pbo`, its config with these entries in `game/config.pbo`.
    pub fn new(world: &Oprw, entries: Vec<Rap>) -> Self {
        let install = Self(tempfile::tempdir().unwrap());
        install.world(world);
        install.config(entries, Vec::new());
        install
    }

    pub fn world(&self, world: &Oprw) {
        self.put("game/world.pbo", "isle", &[("isle.wrp", &world.bytes())]);
    }

    /// The config: the entries of the world's class, and the classes beside `CfgWorlds`.
    pub fn config(&self, mut world: Vec<Rap>, others: Vec<Rap>) {
        world.push(Set("worldName", T(r"\isle\isle.wrp")));
        world.push(Set("description", T("The Isle")));
        let mut all = vec![Class("CfgWorlds", "", vec![Class("Isle", "", world)])];
        all.extend(others);
        self.put("game/config.pbo", "isle_c", &[("config.bin", &rap(&all))]);
    }

    pub fn put(&self, pbo: &str, prefix: &str, files: &[(&str, &[u8])]) {
        put(self.0.path(), pbo, prefix, files);
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    pub fn files(&self, folders: &[&str]) -> GameFiles {
        let folders: Vec<PathBuf> = folders.iter().map(|f| self.path(f)).collect();
        GameFiles::open(&folders).unwrap()
    }

    /// Bakes these parts of `Isle` from the folder `game`.
    pub fn try_bake(&self, parts: &[SharedPart]) -> Result<Report, BakeError> {
        self.bake_from(&["game"], &self.files(&["game"]), parts)
    }

    /// Bakes these parts of `Isle` from these folders and models.
    pub fn bake_from(
        &self,
        folders: &[&str],
        models: &dyn ModelSource,
        parts: &[SharedPart],
    ) -> Result<Report, BakeError> {
        let request = Request {
            files: &self.files(folders),
            models,
            world: "isle",
            packs: &self.path("packs"),
            parts,
            tool: "test 1",
        };
        bake(&request, &mut |_| {})
    }

    pub fn bake(&self, parts: &[SharedPart]) -> Report {
        self.try_bake(parts).unwrap()
    }
}

/// An unturned object at this place: east, north, height.
pub const fn at([x, y, z]: [f32; 3]) -> Matrix {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [x, z, y]]
}

/// The same turned a quarter to the left and scaled by 2: right leads north, forward leads west.
pub const fn turned([x, y, z]: [f32; 3]) -> Matrix {
    [
        [0.0, 0.0, 2.0],
        [0.0, 2.0, 0.0],
        [-2.0, 0.0, 0.0],
        [x, z, y],
    ]
}

pub fn file(report: &Report, part: SharedPart) -> PathBuf {
    let pack = Pack::open(Path::new(&report.folder)).unwrap();
    pack.part(&part.key()).unwrap()
}

pub fn rows<T: FlatPart>(report: &Report, part: SharedPart) -> Vec<T> {
    T::read(&file(report, part)).unwrap()
}

pub fn gap(path: &str, why: GapReason) -> Gap {
    Gap {
        path: path.to_owned(),
        why,
    }
}
