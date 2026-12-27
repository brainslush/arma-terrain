use arma_terrain_bake::Report;
use arma_terrain_pack::{Place, PlaceKind, Shape, SharedPart};
use arma_terrain_testkit::oprw::{Matrix, Oprw};
use arma_terrain_testkit::rap::Rap::{self, Class, Set};
use arma_terrain_testkit::rap::Val::{A, F, T};

use crate::common::{at, rows, turned};
use crate::shelf::{model, Box3, Scene};

const BOX: Box3 = ([-1.0, -3.0, 0.0], [1.0, 3.0, 2.0]);

/// The places of a world with one object of each model, all at one spot.
fn places(
    models: &[(&'static str, &str)],
    place: Matrix,
    world: Vec<Rap>,
    others: Vec<Rap>,
) -> (Vec<Place>, Report) {
    let objects = (0_u32..).zip(models).map(|(i, _)| (i, i, place));
    let file = Oprw {
        objects: objects.collect(),
        ..Oprw::default()
    };
    let models = models
        .iter()
        .map(|(name, map)| (*name, model(BOX, &[("map", map)], &[])));
    let scene = Scene::new(file, models.collect());
    scene.install.config(world, others);
    let report = scene.bake(&[SharedPart::Places]);
    (rows(&report, SharedPart::Places), report)
}

fn place(kind: PlaceKind, shape: Shape, detail: &str) -> Place {
    Place {
        shape,
        kind,
        name: String::new(),
        detail: detail.to_owned(),
        size: [0.0; 2],
        angle: 0.0,
    }
}

#[test]
fn a_town_is_a_point_with_name_kind_and_size() {
    let town = vec![
        Set("name", T("Zed Town")),
        Set("type", T("NameVillage")),
        Set("position", A(vec![F(100.0), F(20.0)])),
        Set("radiusA", F(50.0)),
        Set("radiusB", F(40.0)),
        Set("angle", F(30.0)),
    ];
    let names = Class("Names", "", vec![Class("Zed", "", town)]);
    let (found, _) = places(&[], at([0.0; 3]), vec![names], Vec::new());
    let want = Place {
        shape: Shape::Point([100.0, 20.0]),
        kind: PlaceKind::Location,
        name: "Zed Town".to_owned(),
        detail: "NameVillage".to_owned(),
        size: [50.0, 40.0],
        angle: 30.0,
    };
    assert_eq!(found, [want]);
}

#[test]
fn an_object_the_map_has_an_icon_for_is_a_place() {
    let icon = |name| Class(name, "", vec![Set("icon", T(r"ui\x.paa"))]);
    let icons = ["ViewTower", "Tree", "Fence", "Rock"].map(icon).into();
    let models = [
        ("a.p3d", "view-tower"),
        ("b.p3d", "tree"),
        ("c.p3d", "fence"),
        ("d.p3d", "rocks"),
        ("e.p3d", "house"),
    ];
    let control = vec![Class("RscMapControl", "", icons)];
    let (found, _) = places(&models, at([10.0, 20.0, 0.0]), Vec::new(), control);
    let tower = place(PlaceKind::Icon, Shape::Point([10.0, 20.0]), "viewtower");
    assert_eq!(found, [tower]);
}

#[test]
fn a_bridge_is_the_box_of_its_model() {
    let models = [
        (r"r\bridges\bridge_asphalt_f.p3d", ""),
        (r"r\bridges\bridge_asphalt_pathlod_f.p3d", ""),
    ];
    let (found, _) = places(&models, turned([50.0, 60.0, 0.0]), Vec::new(), Vec::new());
    let ring = vec![[56.0, 58.0], [56.0, 62.0], [44.0, 62.0], [44.0, 58.0]];
    let bridge = place(PlaceKind::Bridge, Shape::Area(vec![ring]), "asphalt");
    assert_eq!(found, [bridge]);
}

#[test]
fn taxi_routes_are_lines() {
    let route = |x| A([x, 1.0, x, 9.0].map(F).into());
    let world = vec![
        Set("ilsTaxiIn", route(10.0)),
        Set("ilsTaxiOff", route(20.0)),
    ];
    let (found, _) = places(&[], at([0.0; 3]), world, Vec::new());
    let line = |x| Shape::Line(vec![[x, 1.0], [x, 9.0]]);
    let want = [
        place(PlaceKind::TaxiIn, line(10.0), ""),
        place(PlaceKind::TaxiOff, line(20.0), ""),
    ];
    assert_eq!(found, want);
}
