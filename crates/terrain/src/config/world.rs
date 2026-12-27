//! What the config says about a world.

use super::{Class, GameConfig, Value};
use crate::{GamePath, TerrainError};

/// A world as its class in `CfgWorlds` describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldConfig {
    /// The class name, as the config spells it.
    pub name: String,
    /// The name shown to players; the class name when there is none.
    pub display_name: String,
    /// The world file.
    pub wrp: GamePath,
    /// Metres the heights shown in the game lie above those in the world file.
    pub elevation_offset: f32,
    /// The shapefile with the roads.
    pub roads_shape: Option<GamePath>,
    /// Towns, hills and other named places, as the config lists them.
    pub places: Vec<NamedPlace>,
    /// The main airfield, then the secondary ones.
    pub airfields: Vec<Airfield>,
}

/// A named place on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedPlace {
    /// The name in English.
    pub name: String,
    /// The kind, such as `NameVillage`.
    pub kind: String,
    /// The centre: x, y.
    pub at: [f32; 2],
    /// Half the width and half the length of its area, before it is turned.
    pub half_size: [f32; 2],
    /// How far the area is turned, in the config's degrees.
    pub angle_deg: f32,
}

/// What the config says about an airfield for landing aircraft.
#[derive(Debug, Clone, PartialEq)]
pub struct Airfield {
    /// Where aircraft touch down: x, y.
    pub touchdown: Option<[f32; 2]>,
    /// From the touchdown point out along the approach: x, y, z.
    pub direction: Option<[f32; 3]>,
    /// The route from the runway to the parking place; empty or at least two points.
    pub taxi_in: Vec<[f32; 2]>,
    /// The route from the parking place to the runway; empty or at least two points.
    pub taxi_off: Vec<[f32; 2]>,
}

impl GameConfig {
    /// The names of all worlds that have a world file.
    #[must_use]
    pub fn worlds(&self) -> Vec<String> {
        let worlds = self.class(&["CfgWorlds"]).map(|c| c.classes());
        worlds
            .into_iter()
            .flatten()
            .filter(|c| wrp(*c).is_some())
            .map(|c| c.name().to_owned())
            .collect()
    }

    /// Reads what the config says about a world, named in any case.
    ///
    /// # Errors
    ///
    /// [`TerrainError::NoWorld`] when there is no such world or it names no world file.
    pub fn world(&self, name: &str) -> Result<WorldConfig, TerrainError> {
        let found = self
            .class(&["CfgWorlds", name])
            .and_then(|class| Some((class, wrp(class)?)));
        let Some((class, wrp)) = found else {
            return Err(TerrainError::NoWorld(name.to_owned()));
        };
        let display = class.text("description").filter(|t| !t.is_empty());
        let inside = |name| class.class(name).map_or_else(Vec::new, |c| c.classes());
        let secondary = inside("SecondaryAirports");
        Ok(WorldConfig {
            name: class.name().to_owned(),
            display_name: display.unwrap_or(class.name()).to_owned(),
            wrp,
            elevation_offset: class.number("elevationOffset").unwrap_or_default(),
            roads_shape: class
                .text("newRoadsShape")
                .and_then(|t| GamePath::new(t).ok()),
            places: inside("Names").into_iter().filter_map(place).collect(),
            airfields: std::iter::once(class)
                .chain(secondary)
                .filter_map(airfield)
                .collect(),
        })
    }
}

fn wrp(world: Class<'_>) -> Option<GamePath> {
    GamePath::new(world.text("worldName")?).ok()
}

/// `None` when it has no position.
fn place(class: Class<'_>) -> Option<NamedPlace> {
    let text = |key| class.text(key).unwrap_or_default().to_owned();
    let number = |key| class.number(key).unwrap_or_default();
    Some(NamedPlace {
        name: text("name"),
        kind: text("type"),
        at: first(class, "position")?,
        half_size: [number("radiusA"), number("radiusB")],
        angle_deg: number("angle"),
    })
}

/// `None` when it has neither an axis nor a taxi route.
fn airfield(class: Class<'_>) -> Option<Airfield> {
    let axis = first(class, "ilsPosition").zip(first(class, "ilsDirection"));
    let airfield = Airfield {
        touchdown: axis.map(|(at, _)| at),
        direction: axis.map(|(_, [x, up, y])| [x, y, up]),
        taxi_in: route(class, "ilsTaxiIn"),
        taxi_off: route(class, "ilsTaxiOff"),
    };
    let known = axis.is_some() || !airfield.taxi_in.is_empty() || !airfield.taxi_off.is_empty();
    known.then_some(airfield)
}

/// The first `N` items of a list, when they are numbers.
fn first<const N: usize>(class: Class<'_>, key: &str) -> Option<[f32; N]> {
    let numbers = class.array(key).iter().map_while(Value::number).take(N);
    numbers.collect::<Vec<_>>().try_into().ok()
}

/// The points of a taxi route; none when it has fewer than two or one is not a number.
fn route(class: Class<'_>, key: &str) -> Vec<[f32; 2]> {
    let numbers: Option<Vec<f32>> = class.array(key).iter().map(Value::number).collect();
    let numbers = numbers.unwrap_or_default();
    let (points, _) = numbers.as_chunks::<2>();
    if points.len() < 2 {
        return Vec::new();
    }
    points.to_vec()
}
