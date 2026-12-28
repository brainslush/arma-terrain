//! Which facts and files of the game a part needs, worked out without reading a model.

use std::collections::{BTreeSet, HashSet};
use std::fmt::{Display, Write as _};
use std::path::{Path, PathBuf};

use arma_terrain::{road_files, BuildingClass, Class, ClassParent, GamePath, WorldConfig};
use arma_terrain_pack::SharedPart;

use crate::facts::Facts;
use crate::BakeError;

/// What of a class says how a building is used.
const BUILDING: [&str; 5] = [
    "model",
    "scope",
    "editorSubcategory",
    "vehicleClass",
    "numberOfDoors",
];
/// Which way of writing the facts down [`Needs::found`] is. Goes up whenever the text of the same
/// facts changes; other tools with another version of this crate then do not take the digest for
/// their own.
pub const FORM: u32 = 1;

const PLACE: [&str; 6] = ["position", "name", "type", "radiusA", "radiusB", "angle"];
const AIRFIELD: [&str; 4] = ["ilsPosition", "ilsDirection", "ilsTaxiIn", "ilsTaxiOff"];

/// The facts behind a part, beside those of the parts it is made from.
#[derive(Debug, Default)]
pub struct Needs {
    /// The PBOs its facts come from.
    pub sources: BTreeSet<PathBuf>,
    /// The PBOs that had a say in which facts count, without giving one: they define, hide or
    /// delete a class.
    pub with: BTreeSet<PathBuf>,
    /// The files no PBO holds.
    pub missing: BTreeSet<GamePath>,
    /// All that was looked up: the config's facts, and each file with the checksum of its PBO.
    /// The part changes only when this does.
    pub found: String,
}

impl Needs {
    /// Writes a text down so that no two lists of texts look the same.
    fn text(&mut self, text: &str) {
        // Writing to a text never fails.
        let _ = write!(self.found, "{}:{text};", text.len());
    }

    fn number(&mut self, number: impl Display) {
        self.text(&number.to_string());
    }

    fn numbers(&mut self, numbers: &[f32]) {
        self.number(numbers.len());
        for number in numbers {
            self.number(number);
        }
    }

    fn building(&mut self, class: Option<&BuildingClass>) {
        let Some(class) = class else {
            self.text("no class");
            return;
        };
        self.text(&class.class);
        self.number(class.scope);
        self.text(&class.subcategory);
        self.text(&class.vehicle_class);
        self.number(class.doors);
        self.text(match class.parent {
            ClassParent::House => "house",
            ClassParent::Ruins => "ruins",
            ClassParent::Thing => "thing",
        });
    }

    fn world(&mut self, about: &WorldConfig) {
        self.number(about.places.len());
        for place in &about.places {
            self.text(&place.name);
            self.text(&place.kind);
            self.numbers(&place.at);
            self.numbers(&place.half_size);
            self.number(place.angle_deg);
        }
        self.number(about.airfields.len());
        for airfield in &about.airfields {
            let start = airfield.touchdown.as_ref();
            self.numbers(start.map_or(&[], |at| at));
            let direction = airfield.direction.as_ref();
            self.numbers(direction.map_or(&[], |at| at));
            self.numbers(airfield.taxi_in.as_flattened());
            self.numbers(airfield.taxi_off.as_flattened());
        }
    }

    /// The PBOs that give these values of a class, and those that make it what it is.
    fn values(&mut self, class: Class<'_>, keys: &[&str]) {
        let pbos = class.sources(keys).into_iter();
        self.sources.extend(pbos.map(Path::to_owned));
        self.say(class, keys);
    }

    /// The PBOs that had a say in a class that does not count itself.
    fn say(&mut self, class: Class<'_>, keys: &[&str]) {
        let pbos = class.sources(keys).into_iter().chain(class.makers());
        self.with.extend(pbos.map(Path::to_owned));
    }

    /// The classes inside one. Who deletes or defines them has a say.
    fn inside<'a>(&mut self, class: Option<Class<'a>>) -> Vec<Class<'a>> {
        let Some(class) = class else {
            return Vec::new();
        };
        let pbos = class.removers().into_iter().chain(class.makers());
        self.with.extend(pbos.map(Path::to_owned));
        class.classes()
    }

    fn buildings(&mut self, facts: &Facts<'_>) {
        let used: HashSet<&GamePath> = facts.used().collect();
        for path in facts.used() {
            self.building(facts.class_of(path));
        }
        for class in self.inside(facts.config.class(&["CfgVehicles"])) {
            let model = class.text("model").and_then(|m| GamePath::model(m).ok());
            let Some(model) = model.filter(|m| used.contains(m)) else {
                continue;
            };
            let known = facts.class_of(&model);
            if known.is_some_and(|k| k.class == class.name()) {
                self.values(class, &BUILDING);
            } else {
                self.say(class, &BUILDING);
            }
        }
    }

    /// The names of the icons of the game's map.
    fn icons(&mut self, facts: &Facts<'_>) {
        for name in facts.icons.keys() {
            self.text(name);
        }
        for class in self.inside(facts.config.class(&["RscMapControl"])) {
            if facts.icons.values().any(|icon| icon.name == class.name()) {
                self.values(class, &["icon"]);
            } else {
                self.say(class, &["icon"]);
            }
        }
    }

    fn models(&mut self, facts: &Facts<'_>) -> Result<(), BakeError> {
        for path in facts.used() {
            self.file(facts, path, facts.shelf.holder(path)?.as_deref())?;
        }
        Ok(())
    }

    fn game_file(&mut self, facts: &Facts<'_>, path: &GamePath) -> Result<(), BakeError> {
        self.file(facts, path, facts.files.holder(path)?)
    }

    fn file(
        &mut self,
        facts: &Facts<'_>,
        path: &GamePath,
        holder: Option<&Path>,
    ) -> Result<(), BakeError> {
        let sum = holder.map(|pbo| facts.checksum(pbo)).transpose()?;
        self.text(path.as_str());
        self.text(&sum.map_or_else(String::new, |sum| sum.to_string()));
        match holder {
            Some(pbo) => {
                self.sources.insert(pbo.to_owned());
            }
            None => {
                self.missing.insert(path.clone());
            }
        }
        Ok(())
    }
}

/// The parts a part is made from.
pub const fn inputs(part: SharedPart) -> &'static [SharedPart] {
    match part {
        SharedPart::ModelSolids => &[SharedPart::Models],
        SharedPart::Objects => &[SharedPart::Models, SharedPart::ModelSolids],
        SharedPart::Buildings | SharedPart::Walls => &[SharedPart::Objects],
        SharedPart::Rocks => &[
            SharedPart::Objects,
            SharedPart::ModelSolids,
            SharedPart::Heights,
        ],
        SharedPart::RockAreas => &[SharedPart::Rocks],
        _ => &[],
    }
}

/// The facts `part` needs.
pub fn of(part: SharedPart, facts: &Facts<'_>) -> Result<Needs, BakeError> {
    let mut needs = Needs::default();
    needs.number(facts.checksum(&facts.home)?);
    needs.text(facts.about.wrp.as_str());
    needs.sources.insert(facts.home.clone());
    let world = facts.config.class(&["CfgWorlds", &facts.about.name]);
    match part {
        SharedPart::Models => needs.models(facts)?,
        SharedPart::Buildings | SharedPart::Walls => needs.buildings(facts),
        SharedPart::Roads => {
            if let Some(world) = world {
                needs.values(world, &["newRoadsShape"]);
            }
            if let Some(shape) = &facts.about.roads_shape {
                for path in road_files(shape)? {
                    needs.game_file(facts, &path)?;
                }
            }
        }
        SharedPart::Places => {
            needs.models(facts)?;
            needs.world(&facts.about);
            // Who deletes a list of the world has a say.
            needs.inside(world);
            for place in needs.inside(world.and_then(|w| w.class("Names"))) {
                // Without a position it is no place.
                if place.array("position").is_empty() {
                    needs.say(place, &PLACE);
                } else {
                    needs.values(place, &PLACE);
                }
            }
            let others = needs.inside(world.and_then(|w| w.class("SecondaryAirports")));
            for airfield in world.into_iter().chain(others) {
                needs.values(airfield, &AIRFIELD);
            }
            needs.icons(facts);
            if facts.has_runway() {
                for path in facts.world.materials() {
                    needs.game_file(facts, path)?;
                }
            }
        }
        SharedPart::Icons => {
            needs.icons(facts);
            for icon in facts.icons.values() {
                needs.game_file(facts, &icon.texture)?;
            }
        }
        SharedPart::Heights
        | SharedPart::ModelSolids
        | SharedPart::Objects
        | SharedPart::Forest
        | SharedPart::Water
        | SharedPart::Rocks
        | SharedPart::RockAreas => {}
    }
    Ok(needs)
}
