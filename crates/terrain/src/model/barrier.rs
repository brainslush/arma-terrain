//! Walls and bridges, which are known by their class or path.

use crate::{BuildingClass, GamePath};

/// What a wall is built as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WallKind {
    /// A wall of stone, concrete or metal.
    Wall,
    /// A fence.
    Fence,
    /// Sandbags, filled baskets and razor wire.
    Fortification,
}

/// The facts of a wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallFacts {
    /// What it is built as.
    pub kind: WallKind,
    /// Whether an army put it up.
    pub military: bool,
}

/// What a bridge carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BridgeKind {
    /// A highway.
    Highway,
    /// An asphalt road.
    Asphalt,
    /// A concrete road.
    Concrete,
    /// Anything else, such as a footpath.
    Other,
}

/// The facts of a wall, fence or fortification, from its class, else from its path.
///
/// Mounds of earth and crash barriers along roads are none.
#[must_use]
pub fn wall_of(model: &GamePath, class: Option<&BuildingClass>) -> Option<WallFacts> {
    let path = model.as_str();
    let Some(class) = class else {
        let file = file_name(path);
        let kind = if path.contains(r"\fortification\") {
            WallKind::Fortification
        } else if file.contains("fence") {
            WallKind::Fence
        } else if path.contains(r"\walls\") {
            WallKind::Wall
        } else {
            return None;
        };
        return Some(WallFacts {
            kind,
            military: path.contains(r"\mil\") || is_military(file),
        });
    };
    let subcategory = class.short_subcategory();
    let kind = match class.vehicle_class.as_str() {
        "Structures_Walls" => WallKind::Wall,
        "Structures_Fences" => WallKind::Fence,
        "Fortifications" if subcategory != "Transportation" => WallKind::Fortification,
        _ => return None,
    };
    let name = class.class.to_lowercase();
    // Fences of farms are in the subcategory Military too, so for them the name decides.
    let listed = kind == WallKind::Fortification && subcategory == "Military";
    (!name.starts_with("land_mound")).then(|| WallFacts {
        kind,
        military: listed || is_military(&name),
    })
}

fn is_military(name: &str) -> bool {
    let marks = ["hbarrier", "bagfence", "razorwire", "bagbunker"];
    name.starts_with("land_mil_")
        || name.starts_with("mil_")
        || marks.iter().any(|m| name.contains(m))
}

/// What a bridge carries, from its path; `None` when the model is no bridge.
///
/// Worlds place each bridge twice, the second time as an unseen `*_pathlod_f` to walk on. Only
/// the one that is seen counts.
#[must_use]
pub fn bridge_of(model: &GamePath) -> Option<BridgeKind> {
    let path = model.as_str();
    let file = file_name(path);
    let is_bridge = path.contains(r"\bridges\") && file.starts_with("bridge_");
    if !is_bridge || file.contains("pathlod") {
        return None;
    }
    Some(if file.contains("highway") {
        BridgeKind::Highway
    } else if file.contains("asphalt") {
        BridgeKind::Asphalt
    } else if file.contains("concrete") {
        BridgeKind::Concrete
    } else {
        BridgeKind::Other
    })
}

fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}
