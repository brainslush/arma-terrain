//! What an object is for a map.

use super::{LodKind, Model};

/// What an object is for a map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectClass {
    /// A tree.
    Tree,
    /// A bush.
    Bush,
    /// A rock.
    Rock,
    /// A wall, a fence or another barrier.
    Wall,
    /// A building or another large structure.
    Building,
    /// Anything else, such as loose things, signs and furniture.
    Other,
}

/// Values of `map` that only structures have.
const STRUCTURES: [&str; 17] = [
    "bunker",
    "chapel",
    "church",
    "cross",
    "fortress",
    "fountain",
    "fuelstation",
    "hospital",
    "lighthouse",
    "powersolar",
    "powerwave",
    "powerwind",
    "ruin",
    "tourism",
    "transmitter",
    "view-tower",
    "watertower",
];

impl Model {
    /// What the model is for a map: from the properties of Geometry and View Geometry, else
    /// from the surfaces bullets hit.
    #[must_use]
    pub fn class(&self) -> ObjectClass {
        let get = |name| {
            let lods = [LodKind::Geometry, LodKind::ViewGeometry];
            let mut lods = lods.into_iter().filter_map(|k| self.lod(k));
            lods.find_map(|l| l.property(name))
                .map_or_else(String::new, str::to_lowercase)
        };
        let (map, class, damage) = (get("map"), get("class"), get("damage"));
        if get("rock") == "1" || map == "rock" || map == "rocks" {
            return ObjectClass::Rock;
        }
        if map.contains("tree") || class.starts_with("tree") {
            return ObjectClass::Tree;
        }
        if map.contains("bush") || class.starts_with("bush") {
            return ObjectClass::Bush;
        }
        if map == "wall" || map == "fence" {
            return ObjectClass::Wall;
        }
        let structure =
            ["house", "housesimulated", "church"].contains(&class.as_str()) || damage == "building";
        match map.as_str() {
            "house" | "building" if structure => return ObjectClass::Building,
            // Loose things such as containers, and what the map does not draw.
            "house" | "building" | "shipwreck" | "hide" => return ObjectClass::Other,
            // Signs and power poles fall like trees.
            "" if damage == "tree" => return ObjectClass::Other,
            map if STRUCTURES.contains(&map) => return ObjectClass::Building,
            _ => {}
        }
        self.class_by_surface().unwrap_or(if structure {
            ObjectClass::Building
        } else {
            ObjectClass::Other
        })
    }

    fn class_by_surface(&self) -> Option<ObjectClass> {
        let lod = self
            .lod(LodKind::FireGeometry)
            .or_else(|| self.lod(LodKind::Geometry))?;
        let materials = lod.mesh.iter().flat_map(|m| &m.materials);
        let names: Vec<String> = materials
            .flat_map(|m| [stem(&m.path), stem(&m.surface)])
            .collect();
        let has = |words: &[&str]| names.iter().any(|n| words.iter().any(|w| n.contains(w)));
        if has(&["granite", "rock", "stone_rough", "boulder"]) {
            Some(ObjectClass::Rock)
        } else if has(&["foliage"]) {
            let tree = has(&["wood"]);
            Some(if tree {
                ObjectClass::Tree
            } else {
                ObjectClass::Bush
            })
        } else {
            None
        }
    }
}

/// The file's name without folders and ending, in lower case.
fn stem(path: &str) -> String {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    name.split('.').next().unwrap_or(name).to_lowercase()
}
