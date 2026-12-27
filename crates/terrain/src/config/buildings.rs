//! The classes of buildings and loose things.

use std::collections::HashMap;

use super::{Class, GameConfig};
use crate::GamePath;

/// Which family a class belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassParent {
    /// A building that stands.
    House,
    /// A ruin.
    Ruins,
    /// A loose thing (`ThingX`), such as a crate.
    Thing,
}

/// The class of `CfgVehicles` a model is known by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildingClass {
    /// The class name.
    pub class: String,
    /// `scope`: 2 for classes shown in the editor.
    pub scope: i32,
    /// `editorSubcategory`, or empty.
    pub subcategory: String,
    /// `vehicleClass`, or empty.
    pub vehicle_class: String,
    /// How many doors it has.
    pub doors: u32,
    /// Its family.
    pub parent: ClassParent,
}

impl BuildingClass {
    /// The subcategory without the `EdSubcat_` all of the game's start with.
    pub(crate) fn short_subcategory(&self) -> &str {
        let name = self.subcategory.as_str();
        name.strip_prefix("EdSubcat_").unwrap_or(name)
    }
}

/// The classes of all models that are buildings or loose things.
#[derive(Debug, Clone, Default)]
pub struct BuildingClasses(HashMap<GamePath, BuildingClass>);

impl BuildingClasses {
    /// The class of a model.
    ///
    /// Of several, those with scope 2 come first, then the shortest name, then the
    /// alphabetical order.
    #[must_use]
    pub fn of(&self, model: &GamePath) -> Option<&BuildingClass> {
        self.0.get(model)
    }
}

impl GameConfig {
    /// Collects the classes of all models that are buildings or loose things.
    #[must_use]
    pub fn building_classes(&self) -> BuildingClasses {
        let mut best = HashMap::new();
        let vehicles = self.class(&["CfgVehicles"]).map(|c| c.classes());
        for (model, class) in vehicles.into_iter().flatten().filter_map(building) {
            let rank = |c: &BuildingClass| (c.scope != 2, c.class.len(), c.class.clone());
            if best.get(&model).is_none_or(|b| rank(&class) < rank(b)) {
                best.insert(model, class);
            }
        }
        BuildingClasses(best)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "small whole numbers; anything else ends at the nearest bound"
)]
fn building(class: Class<'_>) -> Option<(GamePath, BuildingClass)> {
    let model = GamePath::model(class.text("model")?).ok()?;
    let parent = if class.is_kind_of("Ruins") {
        ClassParent::Ruins
    } else if class.is_kind_of("ThingX") {
        ClassParent::Thing
    } else if class.is_kind_of("Building") {
        ClassParent::House
    } else {
        return None;
    };
    let text = |key| class.text(key).unwrap_or_default().to_owned();
    let number = |key| class.number(key).unwrap_or_default();
    let building = BuildingClass {
        class: class.name().to_owned(),
        scope: number("scope") as i32,
        subcategory: text("editorSubcategory"),
        vehicle_class: text("vehicleClass"),
        doors: number("numberOfDoors") as u32,
        parent,
    };
    Some((model, building))
}
