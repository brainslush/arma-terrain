use arma_terrain::{
    bridge_of, wall_of, Bounds, BridgeKind, BuildingClass, BuildingFacts, BuildingKind,
    ClassParent, GamePath, Lod, LodKind, Mesh, Model, Selection, WallFacts, WallKind,
};

use crate::common::model::{add_box, lod, model, shaped};

fn class(subcategory: &str, vehicle_class: &str, parent: ClassParent) -> BuildingClass {
    BuildingClass {
        class: "Land_X_F".into(),
        scope: 2,
        subcategory: subcategory.into(),
        vehicle_class: vehicle_class.into(),
        doors: 0,
        parent,
    }
}

/// A LOD that names a building and is four metres wide and six long.
fn named(map: &str) -> Lod {
    Lod {
        bounds: Bounds {
            min: [-2.0, -3.0, 0.0],
            max: [2.0, 3.0, 9.0],
        },
        ..lod(LodKind::Other, &[("Map", map)])
    }
}

/// A Geometry of this height.
fn tall(height: f32) -> Lod {
    Lod {
        bounds: Bounds {
            min: [0.0, 0.0, -1.0],
            max: [1.0, 1.0, height - 1.0],
        },
        ..lod(LodKind::Geometry, &[])
    }
}

/// A mesh with a flat square metre at each height.
fn levels(heights: &[f32]) -> Mesh {
    let mut mesh = Mesh::default();
    for &up in heights {
        // The bottom of a box without height: two triangles at `up`.
        add_box(&mut mesh, [0.0, 0.0, up], [1.0, 1.0, up], None);
    }
    mesh
}

fn facts(lods: Vec<Lod>, class: Option<&BuildingClass>) -> BuildingFacts {
    model(lods).building(class).unwrap()
}

#[test]
fn a_building_is_named_by_any_lod() {
    let house = facts(vec![tall(5.0), named(" House ")], None);
    let corners = [[-2.0, -3.0], [2.0, -3.0], [2.0, 3.0], [-2.0, 3.0]];
    assert_eq!(house.footprint, corners);
    for map in ["tree", "", "ruin"] {
        assert_eq!(model(vec![named(map)]).building(None), None, "{map:?}");
    }
    // A box without an area is no footprint.
    let flat = lod(LodKind::Geometry, &[("map", "house")]);
    assert_eq!(model(vec![flat]).building(None), None);
}

#[test]
fn height_is_that_of_the_geometry() {
    let whole = Bounds {
        min: [0.0; 3],
        max: [1.0, 1.0, 7.0],
    };
    let height = |lods| {
        let model = Model::new(whole, -100.0, lods).unwrap();
        model.building(None).map(|b| b.height_m)
    };
    assert_eq!(height(vec![named("house"), tall(5.0)]), Some(5.0));
    assert_eq!(height(vec![named("house"), tall(0.1)]), Some(0.5));
    assert_eq!(height(vec![named("house")]), Some(7.0));
}

#[test]
fn floors_are_the_flat_levels_of_the_roadway() {
    let floors = |mesh| facts(vec![named("house"), shaped(LodKind::Roadway, mesh)], None).floors;
    // Levels less than two metres above the last one belong to it.
    assert_eq!(floors(levels(&[6.4, 0.1, 3.2, 0.4, 7.0])), 3);
    assert_eq!(floors(levels(&[])), 0);
    // A box has a flat bottom and top, its upright sides are no floors.
    let mut stairs = Mesh::default();
    add_box(&mut stairs, [0.0; 3], [1.0, 1.0, 5.0], None);
    assert_eq!(floors(stairs), 2);
    let mut broken = levels(&[0.0, 3.0]);
    broken.points[..8].fill([f32::NAN; 3]);
    assert_eq!(floors(broken), 1);
}

#[test]
fn kind_comes_from_the_config_else_the_map_property() {
    use BuildingKind::{
        Clutter, Commercial, Industrial, Infrastructure, Military, Religious, Residential, Ruin,
        Transport,
    };
    use ClassParent::{House, Ruins, Thing};
    let rows = [
        (
            "Residential_Village",
            "Structures_Village",
            House,
            Residential,
        ),
        ("Services", "Structures_Commercial", House, Commercial),
        (
            "Residential_City",
            "Structures_Commercial",
            House,
            Commercial,
        ),
        ("Military", "Structures_Military", House, Military),
        ("Airports", "Structures_Military", House, Military),
        ("Airports", "Structures_Transport", House, Transport),
        ("Storage", "Container", Thing, Clutter),
        ("Cemetery", "Dead_bodies", House, Clutter),
        ("Residential_Village", "Ruins", Ruins, Ruin),
        (
            "Utilities",
            "Structures_Infrastructure",
            House,
            Infrastructure,
        ),
        ("Sports", "Structures_Town", House, Clutter),
        ("Religious", "Structures_Town", House, Religious),
        ("Industrial", "Structures_Infrastructure", House, Industrial),
        ("Unknown", "", House, Residential),
        ("Unknown", "Structures_Transport", House, Transport),
        ("Walls", "Structures_Military", House, Clutter),
        ("Lamps", "Structures_Infrastructure", House, Clutter),
    ];
    let kind = |lods: Vec<Lod>, class: Option<&BuildingClass>| facts(lods, class).kind;
    for (subcategory, vehicle_class, parent, expected) in rows {
        let class = class(&format!("EdSubcat_{subcategory}"), vehicle_class, parent);
        let found = kind(vec![named("church"), tall(8.0)], Some(&class));
        assert_eq!(found, expected, "{class:?}");
    }
    for (map, expected) in [
        ("house", Residential),
        ("building", Residential),
        ("Church", Religious),
        ("chapel", Religious),
        ("fortress", Military),
        ("bunker", Military),
        ("barracks", Military),
        ("fuelstation", Commercial),
        ("office", Commercial),
        ("hospital", Infrastructure),
        ("warehouse", Industrial),
    ] {
        assert_eq!(kind(vec![named(map), tall(8.0)], None), expected, "{map}");
    }
    // Small things nobody can stand on are clutter, but a small ruin is a ruin.
    let small = || vec![named("house"), tall(2.9)];
    assert_eq!(kind(small(), None), Clutter);
    assert_eq!(kind(vec![named("house"), tall(3.0)], None), Residential);
    let ruin = class("", "", Ruins);
    assert_eq!(kind(small(), Some(&ruin)), Ruin);
    let walkable = [small(), vec![shaped(LodKind::Roadway, levels(&[0.0]))]].concat();
    assert_eq!(kind(walkable, None), Residential);
    let with_position = [small(), vec![position("pos1")]].concat();
    assert_eq!(kind(with_position, None), Residential);
}

/// Paths with one point of this name.
fn position(name: &str) -> Lod {
    let mesh = Mesh {
        points: vec![[0.0; 3]],
        selections: vec![Selection {
            name: name.into(),
            points: vec![0],
            faces: Vec::new(),
        }],
        ..Mesh::default()
    };
    shaped(LodKind::Paths, mesh)
}

#[test]
fn enterable_needs_a_roadway_and_a_way_in() {
    let roadway = || shaped(LodKind::Roadway, levels(&[0.0]));
    let enterable = |lods: Vec<Lod>, class: Option<&BuildingClass>| {
        facts([vec![named("house"), tall(5.0)], lods].concat(), class).enterable
    };
    let with_doors = |parent| BuildingClass {
        doors: 2,
        ..class("", "", parent)
    };
    let house = with_doors(ClassParent::House);
    assert!(!enterable(vec![roadway()], None));
    assert!(enterable(vec![roadway()], Some(&house)));
    assert!(!enterable(vec![], Some(&house)));
    assert!(enterable(vec![roadway(), position("Pos12")], None));
    assert!(!enterable(vec![roadway(), position("position")], None));
    let loose = with_doors(ClassParent::Thing);
    assert!(!enterable(vec![roadway(), position("pos1")], Some(&loose)));

    let roof = |name, up: f32| {
        let mut mesh = Mesh::default();
        add_box(&mut mesh, [-1.0, -1.0, up], [2.0, 2.0, up + 0.2], name);
        shaped(LodKind::ViewGeometry, mesh)
    };
    assert!(enterable(vec![roadway(), roof(None, 3.0)], None));
    // Too high, below, or a door that may stand open.
    assert!(!enterable(vec![roadway(), roof(None, 31.0)], None));
    assert!(!enterable(vec![roadway(), roof(None, -1.0)], None));
    assert!(!enterable(vec![roadway(), roof(Some("Door_1"), 3.0)], None));
}

#[test]
fn walls_and_bridges_by_class_and_path() {
    use WallKind::{Fence, Fortification, Wall};
    let path = |p: &str| GamePath::new(p).unwrap();
    let by_class = [
        (
            "Land_Stone_8m_F",
            "Residential_Village",
            "Structures_Walls",
            Some((Wall, false)),
        ),
        (
            "Land_Net_Fence_8m_F",
            "Residential_City",
            "Structures_Fences",
            Some((Fence, false)),
        ),
        (
            "Land_HBarrier_Big_F",
            "Military",
            "Fortifications",
            Some((Fortification, true)),
        ),
        // The farm's wire fence is listed as military too; only the name tells.
        (
            "Land_Wired_Fence_8m_F",
            "Military",
            "Structures_Fences",
            Some((Fence, false)),
        ),
        (
            "Land_Mil_WiredFence_F",
            "Military",
            "Structures_Fences",
            Some((Fence, true)),
        ),
        // Earth mounds and crash barriers.
        (
            "Land_Mound02_8m_F",
            "Residential_Village",
            "Fortifications",
            None,
        ),
        (
            "Land_Crash_barrier_F",
            "Transportation",
            "Fortifications",
            None,
        ),
        ("Land_House_F", "Military", "Structures_Military", None),
    ];
    let facts =
        |f: Option<(WallKind, bool)>| f.map(|(kind, military)| WallFacts { kind, military });
    for (name, subcategory, vehicle_class, expected) in by_class {
        let subcategory = format!("EdSubcat_{subcategory}");
        let class = BuildingClass {
            class: name.into(),
            ..class(&subcategory, vehicle_class, ClassParent::House)
        };
        // The class decides, whatever the path says.
        let found = wall_of(&path(r"a3\walls\x.p3d"), Some(&class));
        assert_eq!(found, facts(expected), "{name}");
    }
    let by_path = [
        (
            r"a3\structures_f\mil\fortification\hbarrier_1_f.p3d",
            Some((Fortification, true)),
        ),
        (r"a3\structures_f\walls\stone_8m_f.p3d", Some((Wall, false))),
        (
            r"a3\structures_f\walls\net_fence_8m_f.p3d",
            Some((Fence, false)),
        ),
        (r"a3\structures_f\ind\shed\shed_big_f.p3d", None),
    ];
    for (model, expected) in by_path {
        assert_eq!(wall_of(&path(model), None), facts(expected), "{model}");
    }
    let bridges = [
        (
            r"a3\structures_f\bridges\bridge_highway_f.p3d",
            Some(BridgeKind::Highway),
        ),
        (
            r"a3\structures_f\bridges\bridge_asphalt_f.p3d",
            Some(BridgeKind::Asphalt),
        ),
        (
            r"a3\structures_f\bridges\bridge_concrete_f.p3d",
            Some(BridgeKind::Concrete),
        ),
        (
            r"a3\structures_f\bridges\bridge_01_f.p3d",
            Some(BridgeKind::Other),
        ),
        // The same bridge again, only for walking.
        (
            r"a3\structures_f\bridges\bridge_asphalt_pathlod_f.p3d",
            None,
        ),
        (r"a3\structures_f\training\obstacle_bridge_f.p3d", None),
        (r"a3\structures_f\training\bridge_f.p3d", None),
    ];
    for (model, expected) in bridges {
        assert_eq!(bridge_of(&path(model)), expected, "{model}");
    }
}
