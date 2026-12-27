use arma_terrain::{ClassParent, GameConfig, GameFiles, GamePath, TerrainError};
use tempfile::tempdir;

use arma_terrain_testkit::pbo::put;
use arma_terrain_testkit::rap::Rap::{Class, Set};
use arma_terrain_testkit::rap::Val::{A, F, I, T};
use arma_terrain_testkit::rap::{rap, Rap, Val};

fn config(entries: &[Rap]) -> GameConfig {
    let dir = tempdir().unwrap();
    put(dir.path(), "a.pbo", "a", &[("config.bin", &rap(entries))]);
    GameConfig::read(&GameFiles::open(&[dir.path().to_owned()]).unwrap()).unwrap()
}

/// `CfgWorlds` with the class `Isle`, which inherits from `CAWorld`.
fn isle(mut entries: Vec<Rap>) -> GameConfig {
    entries.push(Set("worldName", T(r"\A3\Map_Isle\Isle.wrp")));
    config(&[Class(
        "CfgWorlds",
        "",
        vec![
            Class("CAWorld", "", vec![Set("elevationOffset", F(5.0))]),
            Class("Isle", "CAWorld", entries),
        ],
    )])
}

fn nums(list: &[f32]) -> Val {
    A(list.iter().map(|&n| F(n)).collect())
}

fn path(text: &str) -> GamePath {
    GamePath::new(text).unwrap()
}

#[test]
fn a_world_is_found_in_any_case_with_inherited_values() {
    let config = isle(vec![
        Set("description", T("The Isle")),
        Set("newRoadsShape", T(r"\a3\map_isle\data\roads\roads.shp")),
    ]);
    let world = config.world("iSLE").unwrap();
    assert_eq!((&*world.name, &*world.display_name), ("Isle", "The Isle"));
    assert_eq!(world.wrp, path(r"a3\map_isle\isle.wrp"));
    assert_eq!(world.elevation_offset, 5.0);
    let roads = path(r"a3\map_isle\data\roads\roads.shp");
    assert_eq!(world.roads_shape, Some(roads));
    assert_eq!(config.worlds(), ["Isle"]);
    for name in ["CAWorld", "Nowhere"] {
        let world = config.world(name);
        assert!(matches!(world, Err(TerrainError::NoWorld(n)) if n == name));
    }
}

#[test]
fn places_come_in_definition_order() {
    let config = isle(vec![Class(
        "Names",
        "",
        vec![
            Class(
                "Zed",
                "",
                vec![
                    Set("name", T("Zed Town")),
                    Set("type", T("NameVillage")),
                    Set("position", nums(&[100.0, 200.0])),
                    Set("radiusA", F(50.0)),
                    Set("radiusB", I(40)),
                    Set("angle", F(30.0)),
                ],
            ),
            Class("Nowhere", "", vec![Set("name", T("No position"))]),
            Class(
                "Alpha",
                "",
                vec![Set("name", T("Alpha")), Set("position", nums(&[1.0, 2.0]))],
            ),
        ],
    )]);
    let places = config.world("Isle").unwrap().places;
    let names: Vec<_> = places.iter().map(|p| &*p.name).collect();
    assert_eq!(names, ["Zed Town", "Alpha"]);
    let zed = &places[0];
    assert_eq!((&*zed.kind, zed.at), ("NameVillage", [100.0, 200.0]));
    assert_eq!((zed.half_size, zed.angle_deg), ([50.0, 40.0], 30.0));
}

#[test]
fn an_airfield_needs_an_axis_or_a_taxi_route() {
    let config = isle(vec![
        Set("ilsPosition", nums(&[1534.0, 5033.0])),
        // The game's order: east, up, north.
        Set("ilsDirection", nums(&[-0.25, 0.05, -0.96])),
        Set("ilsTaxiIn", nums(&[0.0, 1.0, 100.0, 2.0])),
        Set("ilsTaxiOff", nums(&[5.0, 5.0])),
        Class(
            "SecondaryAirports",
            "",
            vec![
                Class("Short", "", vec![Set("ilsTaxiIn", nums(&[1.0, 1.0]))]),
                Class("Half", "", vec![Set("ilsPosition", nums(&[1.0, 1.0]))]),
                Class(
                    "Strip",
                    "",
                    vec![Set("ilsTaxiOff", nums(&[10.0, 10.0, 20.0, 10.0]))],
                ),
            ],
        ),
    ]);
    let airfields = config.world("Isle").unwrap().airfields;
    assert_eq!(airfields.len(), 2);
    let main = &airfields[0];
    assert_eq!(main.touchdown, Some([1534.0, 5033.0]));
    assert_eq!(main.direction, Some([-0.25, -0.96, 0.05]));
    assert_eq!(main.taxi_in, [[0.0, 1.0], [100.0, 2.0]]);
    assert_eq!(main.taxi_off, [[0.0; 2]; 0]);
    let strip = &airfields[1];
    assert_eq!((strip.touchdown, strip.direction), (None, None));
    assert_eq!(strip.taxi_off, [[10.0, 10.0], [20.0, 10.0]]);
}

#[test]
fn a_model_is_known_by_its_best_class() {
    let shed = |name, base, scope| {
        let entries = vec![Set("model", T(r"\a3\shed")), Set("scope", I(scope))];
        Class(name, base, entries)
    };
    let model = |name, base, model| Class(name, base, vec![Set("model", T(model))]);
    let config = config(&[Class(
        "CfgVehicles",
        "",
        vec![
            Class("All", "", vec![Set("numberOfDoors", I(2))]),
            Class("Building", "All", vec![]),
            Class(
                "House",
                "Building",
                vec![Set("vehicleClass", T("Structures"))],
            ),
            Class("Ruins", "House", vec![]),
            Class("ThingX", "All", vec![]),
            shed("S", "House", 1),
            shed("Shed_Long", "House", 2),
            shed("Shed_B", "House", 2),
            shed("Shed_A", "House", 2),
            shed("Car", "All", 2),
            model("Shed_Ruins", "Ruins", r"a3\ruin.p3d"),
            model("Box", "ThingX", r"a3\box.p3d"),
            model("OnlyCar", "All", r"a3\car.p3d"),
        ],
    )]);
    let classes = config.building_classes();
    let best = classes.of(&path(r"a3\shed.p3d")).unwrap();
    assert_eq!((&*best.class, best.scope, best.doors), ("Shed_A", 2, 2));
    assert_eq!(best.vehicle_class, "Structures");
    let parent = |model| classes.of(&path(model)).map(|c| c.parent);
    assert_eq!(parent(r"a3\shed.p3d"), Some(ClassParent::House));
    assert_eq!(parent(r"a3\ruin.p3d"), Some(ClassParent::Ruins));
    assert_eq!(parent(r"a3\box.p3d"), Some(ClassParent::Thing));
    assert_eq!(parent(r"a3\car.p3d"), None);
}

#[test]
fn icons_need_a_texture() {
    let icon = Set("icon", T(r"\A3\ui_f\tree_ca.paa"));
    let script = A(vec![
        T("(profilenamespace getvariable 'x')"),
        F(0.0),
        F(0.0),
        F(1.0),
    ]);
    let config = config(&[Class(
        "RscMapControl",
        "",
        vec![
            Class(
                "SmallTree",
                "",
                vec![
                    icon,
                    Set("color", nums(&[0.5, 0.25, 0.0, 1.0])),
                    Set("size", I(12)),
                    Set("importance", T("0.5 * 12 * 0.5")),
                    Set("coefMin", F(0.25)),
                ],
            ),
            Class(
                "Scripted",
                "",
                vec![Set("icon", T("a.paa")), Set("color", script)],
            ),
            Class("Legend", "", vec![Set("size", I(1))]),
            Class("Empty", "", vec![Set("icon", T(""))]),
        ],
    )]);
    let icons = config.map_icons();
    let names: Vec<_> = icons.iter().map(|i| &*i.name).collect();
    assert_eq!(names, ["SmallTree", "Scripted"]);
    let tree = &icons[0];
    assert_eq!(tree.texture, path(r"a3\ui_f\tree_ca.paa"));
    assert_eq!(tree.color, Some([0.5, 0.25, 0.0, 1.0]));
    assert_eq!((tree.size, tree.importance), (Some(12.0), Some(3.0)));
    assert_eq!((tree.coef_min, tree.coef_max), (Some(0.25), None));
    assert_eq!(icons[1].color, None);
}
