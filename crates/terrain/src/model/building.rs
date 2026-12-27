//! Facts of a building, from its model and its class.

use std::collections::HashSet;

use super::solid::{cross, dot, number, sub};
use super::{Lod, LodKind, Mesh, Model};
use crate::{BuildingClass, ClassParent};

/// Values of `map` that make a model a building.
const MAP_VALUES: [&str; 11] = [
    "barracks",
    "building",
    "bunker",
    "chapel",
    "church",
    "fortress",
    "fuelstation",
    "hospital",
    "house",
    "office",
    "warehouse",
];
/// The lowest height of a building.
const MIN_HEIGHT_M: f32 = 0.5;
/// Below this height, a thing nobody can stand on is clutter.
const CLUTTER_BELOW_M: f32 = 3.0;
/// How much a face of a floor may rise.
const FLAT_M: f32 = 0.2;
/// Heights of floors are rounded to this.
const FLOOR_STEP_M: f32 = 0.5;
/// How far a floor is above the one below, at least.
const FLOOR_GAP_M: f32 = 2.0;
/// Where above a walkway the search for a roof starts.
const ROOF_FROM_M: f32 = 0.55;
/// Where above a walkway the search for a roof ends.
const ROOF_TO_M: f32 = 30.5;
/// How many pairs of a walkway and a triangle are looked at, at most. The largest model of the
/// game has 21 million.
const MAX_ROOF_TESTS: usize = 50_000_000;

/// What a building is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuildingKind {
    /// Houses and sheds.
    Residential,
    /// Shops, markets, fuel stations.
    Commercial,
    /// Barracks, towers, bunkers.
    Military,
    /// Factories, warehouses, tanks.
    Industrial,
    /// Power, communication, hospitals.
    Infrastructure,
    /// Airports, seaports, piers.
    Transport,
    /// Churches and chapels.
    Religious,
    /// What is left of a building.
    Ruin,
    /// Containers, graves, benches and other small things.
    Clutter,
}

/// The facts of a building.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildingFacts {
    /// Its corners as right and forward from the model's origin, against the clock from the
    /// one with the lowest values.
    pub footprint: [[f32; 2]; 4],
    /// Its height in metres, at least 0.5.
    pub height_m: f32,
    /// How many levels one can walk on; 0 when the model does not say.
    pub floors: u32,
    /// What it is for.
    pub kind: BuildingKind,
    /// Whether people can go inside.
    pub enterable: bool,
}

impl Model {
    /// The facts of a building; `None` when no LOD names one in its property `map`.
    ///
    /// Without a class from the config, the property `map` tells the kind.
    #[must_use]
    pub fn building(&self, class: Option<&BuildingClass>) -> Option<BuildingFacts> {
        let (named, map) = self.lods.iter().find_map(|lod| {
            let map = lod.property("map")?.to_lowercase();
            MAP_VALUES.contains(&map.as_str()).then_some((lod, map))
        })?;
        let ([west, south, _], [east, north, _]) = (named.bounds.min, named.bounds.max);
        let has_area = west < east && south < north;
        if !has_area || [west, south, east, north].iter().any(|n| !n.is_finite()) {
            return None;
        }
        let geometry = self.lod(LodKind::Geometry);
        let bounds = geometry.map_or(&self.bounds, |g| &g.bounds);
        let height_m = (bounds.max[2] - bounds.min[2]).abs().max(MIN_HEIGHT_M);

        let roadway = self.lod(LodKind::Roadway);
        let walkways = roadway.map_or_else(Vec::new, faces);
        let has_position = self.has_position();
        let base = class.map_or_else(|| kind_of_map(&map), kind_of_class);
        let kind = match base {
            BuildingKind::Ruin => base,
            _ if roadway.is_none() && !has_position && height_m < CLUTTER_BELOW_M => {
                BuildingKind::Clutter
            }
            _ => base,
        };
        let loose = class.is_some_and(|c| c.parent == ClassParent::Thing);
        let has_door = class.is_some_and(|c| c.doors > 0);
        Some(BuildingFacts {
            footprint: [[west, south], [east, south], [east, north], [west, north]],
            height_m,
            floors: floors(&walkways),
            kind,
            enterable: !loose
                && roadway.is_some()
                && (has_position || has_door || self.has_roof_over(&walkways)),
        })
    }

    /// Whether the model names a place to stand: `pos1`, `pos2` and so on.
    fn has_position(&self) -> bool {
        let paths = self.lod(LodKind::Paths).and_then(|l| l.mesh.as_ref());
        let mut selections = paths.into_iter().flat_map(|m| &m.selections);
        selections.any(|s| number(&s.name, "pos").is_some() && !s.points.is_empty())
    }

    /// Whether something is above the middle of any of these faces. Doors do not count, they
    /// may stand open.
    fn has_roof_over(&self, walkways: &[Vec<[f32; 3]>]) -> bool {
        let lod = self.lod(LodKind::ViewGeometry);
        let lod = lod.or_else(|| self.lod(LodKind::Geometry));
        let Some(mesh) = lod.and_then(|l| l.mesh.as_ref()) else {
            return false;
        };
        let doors = door_faces(mesh);
        let is_fixed = |&i: &usize| u32::try_from(i).is_ok_and(|i| !doors.contains(&i));
        let solid = (0..mesh.faces.len()).filter(is_fixed);
        let triangles: Vec<[[f32; 3]; 3]> = solid
            .filter_map(|i| mesh.corners(i))
            .flat_map(|face| {
                let edges = face.windows(2).skip(1);
                let fan = edges.map(|edge| [face[0], edge[0], edge[1]]);
                fan.collect::<Vec<_>>()
            })
            .collect();
        let pairs = walkways.iter().flat_map(|face| {
            let from = middle(face);
            triangles.iter().map(move |t| (from, t))
        });
        pairs
            .take(MAX_ROOF_TESTS)
            .filter_map(|(from, triangle)| height_above(from, triangle))
            .any(|height| (ROOF_FROM_M..=ROOF_TO_M).contains(&height))
    }
}

/// The faces of a LOD that have an area.
fn faces(lod: &Lod) -> Vec<Vec<[f32; 3]>> {
    let mesh = lod.mesh.iter();
    let faces = mesh.flat_map(|m| (0..m.faces.len()).filter_map(|i| m.corners(i)));
    faces.filter(|f| f.len() >= 3).collect()
}

fn door_faces(mesh: &Mesh) -> HashSet<u32> {
    let is_door = |name: &str| {
        let head = name.get(..4);
        head.is_some_and(|h| h.eq_ignore_ascii_case("door"))
    };
    let doors = mesh.selections.iter().filter(|s| is_door(&s.name));
    doors.flat_map(|s| s.faces.iter().copied()).collect()
}

fn floors(walkways: &[Vec<[f32; 3]>]) -> u32 {
    let level = |face: &Vec<[f32; 3]>| {
        let heights = || face.iter().map(|p| p[2]);
        let low = heights().fold(f32::MAX, f32::min);
        let high = heights().fold(f32::MIN, f32::max);
        let height = f32::midpoint(low, high);
        (high - low < FLAT_M).then(|| (height / FLOOR_STEP_M).round() * FLOOR_STEP_M)
    };
    let mut levels: Vec<f32> = walkways.iter().filter_map(level).collect();
    levels.sort_by(f32::total_cmp);
    let mut count = 0;
    let mut last = f32::NEG_INFINITY;
    for level in levels {
        if level - last >= FLOOR_GAP_M {
            count += 1;
            last = level;
        }
    }
    count
}

fn middle(face: &[[f32; 3]]) -> [f32; 3] {
    #[expect(clippy::cast_precision_loss, reason = "a face has few corners")]
    let share = 1.0 / face.len() as f32;
    let mut middle = [0.0; 3];
    for corner in face {
        for (sum, n) in middle.iter_mut().zip(corner) {
            *sum += n * share;
        }
    }
    middle
}

/// How far a triangle is straight above a point (Möller and Trumbore's test).
fn height_above(from: [f32; 3], [a, b, c]: &[[f32; 3]; 3]) -> Option<f32> {
    const UP: [f32; 3] = [0.0, 0.0, 1.0];
    let (side, other) = (sub(*b, *a), sub(*c, *a));
    let across = cross(UP, other);
    let scale = dot(side, across);
    if scale.abs() < 1e-8 {
        return None;
    }
    let to_point = sub(from, *a);
    let first = dot(to_point, across) / scale;
    let turned = cross(to_point, side);
    let second = dot(UP, turned) / scale;
    let hit = first >= 0.0 && second >= 0.0 && first + second <= 1.0;
    hit.then(|| dot(other, turned) / scale)
}

fn kind_of_map(map: &str) -> BuildingKind {
    match map {
        "church" | "chapel" => BuildingKind::Religious,
        "fortress" | "bunker" | "barracks" => BuildingKind::Military,
        "fuelstation" | "office" => BuildingKind::Commercial,
        "warehouse" => BuildingKind::Industrial,
        "hospital" => BuildingKind::Infrastructure,
        _ => BuildingKind::Residential,
    }
}

fn kind_of_class(class: &BuildingClass) -> BuildingKind {
    match class.parent {
        ClassParent::Ruins => return BuildingKind::Ruin,
        ClassParent::Thing => return BuildingKind::Clutter,
        ClassParent::House => {}
    }
    match (class.short_subcategory(), class.vehicle_class.as_str()) {
        (
            "Cemetery" | "Sports" | "Wrecks" | "Walls" | "Fences" | "Lamps" | "Signs" | "Garbage"
            | "Furniture",
            _,
        ) => BuildingKind::Clutter,
        (_, "Structures_Military") => BuildingKind::Military,
        ("Market" | "Services", _) | (_, "Structures_Commercial") => BuildingKind::Commercial,
        (s, _) if s.starts_with("Residential_") => BuildingKind::Residential,
        ("Military", _) => BuildingKind::Military,
        ("Industrial" | "Storage", _) => BuildingKind::Industrial,
        ("Utilities", _) => BuildingKind::Infrastructure,
        ("Airports" | "Seaports", _) => BuildingKind::Transport,
        ("Religious", _) => BuildingKind::Religious,
        (_, vehicle_class) => kind_of_vehicle_class(vehicle_class),
    }
}

/// The kind where the subcategory does not tell.
fn kind_of_vehicle_class(name: &str) -> BuildingKind {
    match name {
        "Structures_Industrial" | "Cargo" => BuildingKind::Industrial,
        "Structures_Infrastructure" => BuildingKind::Infrastructure,
        "Structures_Transport" => BuildingKind::Transport,
        "Market" => BuildingKind::Commercial,
        "Ruins" => BuildingKind::Ruin,
        "Container" | "Dead_bodies" | "Structures_Sports" => BuildingKind::Clutter,
        _ => BuildingKind::Residential,
    }
}
