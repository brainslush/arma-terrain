//! The icons the game draws on its map.

use super::{Class, GameConfig, Value};
use crate::GamePath;

/// An icon of the game's map, from a class of `RscMapControl`.
#[derive(Debug, Clone, PartialEq)]
pub struct MapIcon {
    /// The class name, such as `SmallTree`.
    pub name: String,
    /// The picture.
    pub texture: GamePath,
    /// The size at the default scale.
    pub size: Option<f32>,
    /// Red, green, blue and alpha from 0 to 1; `None` when a script works it out.
    pub color: Option<[f32; 4]>,
    /// How early the icon shows when zooming in.
    pub importance: Option<f32>,
    /// The smallest scale of the icon.
    pub coef_min: Option<f32>,
    /// The largest scale of the icon.
    pub coef_max: Option<f32>,
}

impl GameConfig {
    /// The map's icons, as the config lists them.
    #[must_use]
    pub fn map_icons(&self) -> Vec<MapIcon> {
        let control = self.class(&["RscMapControl"]).map(|c| c.classes());
        control.into_iter().flatten().filter_map(icon).collect()
    }
}

/// `None` when the class has no picture.
fn icon(class: Class<'_>) -> Option<MapIcon> {
    let color: Option<Vec<f32>> = class.array("color").iter().map(Value::number).collect();
    Some(MapIcon {
        name: class.name().to_owned(),
        texture: GamePath::new(class.text("icon")?).ok()?,
        size: class.number("size"),
        color: color.and_then(|c| c.try_into().ok()),
        importance: class.number("importance"),
        coef_min: class.number("coefMin"),
        coef_max: class.number("coefMax"),
    })
}
