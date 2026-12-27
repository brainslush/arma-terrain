use arma_terrain_pack::{Building, BuildingKind, Shape, SharedPart};
use arma_terrain_testkit::oprw::Oprw;
use arma_terrain_testkit::rap::Rap::{Class, Set};
use arma_terrain_testkit::rap::Val::T;

use crate::common::{at, rows, turned};
use crate::shelf::{model, Scene};

#[test]
fn a_buildings_footprint_stands_where_the_object_does() {
    let world = Oprw {
        objects: vec![
            (1, 0, at([100.0, 60.0, 0.0])),
            (2, 1, turned([100.0, 60.0, 5.0])),
        ],
        ..Oprw::default()
    };
    let house = ([1.0, 2.0, 0.0], [5.0, 4.0, 3.0]);
    let models = vec![
        ("pole.p3d", model(([0.0; 3], [1.0; 3]), &[], &[])),
        ("house.p3d", model(house, &[("map", "House")], &[])),
    ];
    let scene = Scene::new(world, models);
    let class = vec![
        Set("model", T(r"\house")),
        Set("vehicleClass", T("Structures_Military")),
    ];
    let vehicles = vec![
        Class("Building", "", vec![]),
        Class("Land_House", "Building", class),
    ];
    let vehicles = vec![Class("CfgVehicles", "", vehicles)];
    scene.install.config(Vec::new(), vehicles);
    let buildings: Vec<Building> =
        rows(&scene.bake(&[SharedPart::Buildings]), SharedPart::Buildings);
    let ring = vec![[96.0, 62.0], [96.0, 70.0], [92.0, 70.0], [92.0, 62.0]];
    let want = Building {
        shape: Shape::Area(vec![ring]),
        object: 1,
        height_m: 6.0,
        kind: BuildingKind::Military,
        floors: 0,
        enterable: false,
    };
    assert_eq!(buildings, [want]);
}
