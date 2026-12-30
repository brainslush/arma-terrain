//! What the game's files say about the terrain, each read once.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use arma_terrain::{
    BuildingClass, BuildingClasses, BuildingFacts, GameConfig, GameFiles, GamePath, MapIcon,
    TerrainError, World, WorldConfig,
};
use arma_terrain_pack::{pbo_checksum, Checksum, Object, ObjectClass, Objects, PackError, Solid};

use crate::parts::icons::name;
use crate::shape::{is_box, transform, world_box, Box3};
use crate::{BakeError, ModelSource, Request};

/// The facts of one terrain.
pub struct Facts<'a> {
    pub files: &'a GameFiles,
    pub shelf: &'a dyn ModelSource,
    pub config: GameConfig,
    pub classes: BuildingClasses,
    pub about: WorldConfig,
    pub world: World,
    /// The icons of the game's map by name.
    pub icons: BTreeMap<String, MapIcon>,
    /// The PBO of the world file.
    pub home: PathBuf,
    /// The checksum of every PBO, in the order their files count.
    pub checksums: Vec<(PathBuf, Checksum)>,
    /// The models at least one object uses, as places in [`World::models`].
    used: Vec<usize>,
    models: OnceCell<Vec<ModelFacts>>,
    objects: OnceCell<Placed>,
}

/// What is kept of a model.
pub struct ModelFacts {
    pub path: GamePath,
    /// Why the file cannot be used although it is there.
    pub unreadable: Option<String>,
    pub class: ObjectClass,
    pub map: String,
    pub bounds: Box3,
    pub solids: Vec<Solid>,
    /// How many solid pieces have numbers that are none.
    pub bad_solids: usize,
    pub building: Option<BuildingFacts>,
}

impl ModelFacts {
    /// The box round the solid pieces; `None` without any.
    pub fn solids_box(&self) -> Option<Box3> {
        let boxes = self.solids.iter().map(|s| (s.min, s.max));
        boxes.reduce(|a, b| {
            (
                std::array::from_fn(|i| a.0[i].min(b.0[i])),
                std::array::from_fn(|i| a.1[i].max(b.1[i])),
            )
        })
    }
}

/// The map's icons by name, without those a script draws. Of two with one name, that whose
/// class is spelled like it counts, else the first.
fn icons(config: &GameConfig) -> BTreeMap<String, MapIcon> {
    let mut icons: BTreeMap<String, MapIcon> = BTreeMap::new();
    for icon in config.map_icons() {
        let name = name(&icon.name);
        let same = icon.name.eq_ignore_ascii_case(&name);
        let drawn = icon.texture.as_str().starts_with('#');
        if !drawn && (same || !icons.contains_key(&name)) {
            icons.insert(name, icon);
        }
    }
    icons
}

/// The objects that stand somewhere, and how many do not.
pub struct Placed {
    pub objects: Objects,
    pub left_out: usize,
}

impl<'a> Facts<'a> {
    pub fn read(request: &Request<'a>) -> Result<Self, BakeError> {
        let files = request.files;
        let config = GameConfig::read(files)?;
        let about = config.world(request.world).map_err(|e| match e {
            TerrainError::NoWorld(name) => BakeError::NoWorld {
                name,
                worlds: config.worlds(),
            },
            e => e.into(),
        })?;
        let home = files.holder(&about.wrp)?.map(Path::to_owned);
        let home = home.ok_or_else(|| TerrainError::Missing(about.wrp.clone()))?;
        let world = World::read(files, &about.wrp)?;
        let mut is_used = vec![false; world.models().len()];
        for model in world.objects().iter().filter_map(|o| o.model) {
            if let Some(is_used) = is_used.get_mut(model as usize) {
                *is_used = true;
            }
        }
        let sums = files.pbos().iter();
        let sums = sums.map(|pbo| Ok((pbo.clone(), pbo_checksum(pbo)?)));
        Ok(Self {
            files,
            checksums: sums.collect::<Result<_, PackError>>()?,
            shelf: request.models,
            classes: config.building_classes(),
            icons: icons(&config),
            config,
            about,
            world,
            home,
            used: (0..is_used.len()).filter(|&i| is_used[i]).collect(),
            models: OnceCell::new(),
            objects: OnceCell::new(),
        })
    }

    /// The checksum of a PBO.
    pub fn checksum(&self, pbo: &Path) -> Result<Checksum, BakeError> {
        let known = self.checksums.iter().find(|(path, _)| path == pbo);
        Ok(match known {
            Some((_, sum)) => *sum,
            None => pbo_checksum(pbo)?,
        })
    }

    /// The paths of the models objects use, in the order of the world file.
    pub fn used(&self) -> impl Iterator<Item = &GamePath> {
        self.used.iter().map(|&i| &self.world.models()[i])
    }

    /// Whether the config says where aircraft land, so that the ground may show a runway.
    pub fn has_runway(&self) -> bool {
        let mut airfields = self.about.airfields.iter();
        airfields.any(|a| a.touchdown.is_some() && a.direction.is_some())
    }

    /// The class of the config a model is known by.
    pub fn class_of(&self, model: &GamePath) -> Option<&BuildingClass> {
        self.classes.of(model)
    }

    /// The models of [`Facts::used`]. A model's number is its place here.
    pub fn models(&self) -> Result<&[ModelFacts], BakeError> {
        if let Some(models) = self.models.get() {
            return Ok(models);
        }
        let models = self.used().map(|path| self.model(path));
        let models = models.collect::<Result<_, _>>()?;
        Ok(self.models.get_or_init(|| models))
    }

    fn model(&self, path: &GamePath) -> Result<ModelFacts, BakeError> {
        let unusable = |unreadable| ModelFacts {
            path: path.clone(),
            unreadable,
            class: ObjectClass::Other,
            map: String::new(),
            bounds: ([0.0; 3], [0.0; 3]),
            solids: Vec::new(),
            bad_solids: 0,
            building: None,
        };
        if self.shelf.holder(path)?.is_none() {
            return Ok(unusable(None));
        }
        let model = match self.shelf.read(path) {
            Err(TerrainError::Unreadable { why, .. }) => return Ok(unusable(Some(why))),
            model => model?,
        };
        let bounds = (model.bounds().min, model.bounds().max);
        if !is_box(bounds) {
            return Ok(unusable(Some("its size is no number".to_owned())));
        }
        let mut solids: Vec<Solid> = Vec::new();
        solids.extend(model.solids().into_iter().map(|piece| Solid {
            planes: piece.planes,
            min: piece.bounds.min,
            max: piece.bounds.max,
            door: piece.door,
        }));
        let all = solids.len();
        solids.retain(|s| {
            let numbers = s.planes.as_flattened().iter().all(|v| v.is_finite());
            !s.planes.is_empty() && numbers && is_box((s.min, s.max))
        });
        Ok(ModelFacts {
            class: match model.class() {
                arma_terrain::ObjectClass::Tree => ObjectClass::Tree,
                arma_terrain::ObjectClass::Bush => ObjectClass::Bush,
                arma_terrain::ObjectClass::Rock => ObjectClass::Rock,
                arma_terrain::ObjectClass::Wall => ObjectClass::Wall,
                arma_terrain::ObjectClass::Building => ObjectClass::Building,
                arma_terrain::ObjectClass::Other => ObjectClass::Other,
            },
            map: model.map().unwrap_or_default(),
            bounds,
            bad_solids: all - solids.len(),
            solids,
            building: model.building(self.class_of(path)),
            ..unusable(None)
        })
    }

    /// The objects by number.
    pub fn objects(&self) -> Result<&Placed, BakeError> {
        if let Some(placed) = self.objects.get() {
            return Ok(placed);
        }
        let models = self.models()?;
        let mut numbers = vec![None; self.world.models().len()];
        for (number, &place) in (0_u32..).zip(&self.used) {
            numbers[place] = Some(number);
        }
        let boxes: Vec<Vec<Box3>> = models
            .iter()
            .map(|m| match &m.solids[..] {
                [] => vec![m.bounds],
                solids => solids.iter().map(|s| (s.min, s.max)).collect(),
            })
            .collect();
        let all = self.world.objects();
        let objects = all.iter().filter_map(|object| {
            let model = *numbers.get(object.model? as usize)?;
            let transform = transform(&object.placement);
            let (min, max) = world_box(&transform, boxes.get(model? as usize)?);
            let known = transform.origin.iter().all(|v| v.is_finite()) && is_box((min, max));
            known.then_some(Object {
                id: object.id,
                model: model?,
                transform,
                min,
                max,
            })
        });
        let objects: Vec<Object> = objects.collect();
        let left_out = all.len() - objects.len();
        let objects = Objects::new(objects, models.len())?;
        Ok(self.objects.get_or_init(|| Placed { objects, left_out }))
    }
}
