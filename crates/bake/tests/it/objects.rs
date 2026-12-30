use arma_terrain_bake::Report;
use arma_terrain_pack::{
    read_models, read_solids, GapReason, Model, Object, ObjectClass, Objects, SharedPart,
};
use arma_terrain_testkit::oprw::{Matrix, Oprw};

use crate::common::{at, file, gap, turned, Install};
use crate::shelf::{model, Box3, Shelf};

const PARTS: [SharedPart; 3] = [
    SharedPart::Models,
    SharedPart::ModelSolids,
    SharedPart::Objects,
];
const POLE: Box3 = ([-1.0, -1.0, 0.0], [1.0, 1.0, 4.0]);

/// A world with objects of the models a, b and c, of which a and c are on the shelf.
fn install(objects: &[(u32, Matrix)]) -> (Install, Shelf) {
    let objects = objects.iter().map(|&(model, at)| (1, model, at));
    let world = Oprw {
        models: vec!["a.p3d", "b.p3d", "c.p3d"],
        objects: objects.collect(),
        ..Oprw::default()
    };
    let install = Install::new(&world, Vec::new());
    install.put("game/models.pbo", "m", &[("x", b"")]);
    let pbo = install.path("game/models.pbo");
    let mut shelf = Shelf::default();
    // Its box is larger than its two pieces.
    let pieces = [
        ([0.0, 0.0, 0.0], [1.0, 2.0, 3.0]),
        ([3.0, 0.0, -1.0], [4.0, 1.0, 0.0]),
    ];
    let all = ([-9.0; 3], [9.0; 3]);
    let house = model(all, &[("map", "House"), ("class", "house")], &pieces);
    shelf.add("a.p3d", pbo.clone(), Some(house));
    shelf.add("c.p3d", pbo, Some(model(POLE, &[], &[])));
    (install, shelf)
}

fn bake(install: &Install, shelf: &Shelf) -> Report {
    install.bake_from(&["game"], shelf, &PARTS).unwrap()
}

fn models(report: &Report) -> Vec<Model> {
    read_models(&file(report, SharedPart::Models)).unwrap()
}

fn objects(report: &Report, models: usize) -> Vec<Object> {
    let objects = Objects::read(&file(report, SharedPart::Objects), models).unwrap();
    objects.as_slice().to_vec()
}

#[test]
fn only_used_models_are_listed_in_the_order_of_the_world_file() {
    let place = at([10.0, 10.0, 0.0]);
    let (install, shelf) = install(&[(2, place), (0, place), (2, place)]);
    let report = bake(&install, &shelf);
    let house = Model {
        path: "a.p3d".to_owned(),
        class: ObjectClass::Building,
        map: "house".to_owned(),
        size: [18.0; 3],
    };
    let pole = Model {
        path: "c.p3d".to_owned(),
        class: ObjectClass::Other,
        map: String::new(),
        size: [2.0, 2.0, 4.0],
    };
    assert_eq!(models(&report), [house, pole]);
    let numbers: Vec<u32> = objects(&report, 2).iter().map(|o| o.model).collect();
    assert_eq!(numbers, [1, 0, 1]);
    let solids = read_solids(&file(&report, SharedPart::ModelSolids), 2).unwrap();
    assert_eq!([solids[0].len(), solids[1].len()], [2, 0]);
    assert_eq!(solids[0][1].min, [3.0, 0.0, -1.0]);
    // Both, though the world file names a third, unused model that is missing.
    assert_eq!(report.gaps, []);
}

#[test]
fn an_objects_box_is_the_one_round_its_solid_pieces() {
    let (install, shelf) = install(&[(0, turned([100.0, 60.0, 5.0])), (2, at([50.0, 50.0, 0.0]))]);
    let objects = objects(&bake(&install, &shelf), 2);
    let find = |model| objects.iter().find(|o| o.model == model).unwrap();
    let house = find(0);
    assert_eq!(house.min, [96.0, 60.0, 3.0]);
    assert_eq!(house.max, [100.0, 68.0, 11.0]);
    assert_eq!(house.transform.apply([1.0, 2.0, 3.0]), [96.0, 62.0, 11.0]);
    let pole = find(1);
    assert_eq!((pole.min, pole.max), ([49.0, 49.0, 0.0], [51.0, 51.0, 4.0]));
}

#[test]
fn a_model_that_cannot_be_used_keeps_its_place() {
    let place = [10.0, 20.0, 3.0];
    let (install, mut shelf) = install(&[(0, at(place)), (1, at(place)), (2, at(place))]);
    shelf.add("a.p3d", install.path("game/models.pbo"), None);
    let no_box = model(([f32::NAN; 3], [1.0; 3]), &[("map", "tree")], &[]);
    shelf.add("c.p3d", install.path("game/models.pbo"), Some(no_box));
    let report = bake(&install, &shelf);
    for (model, path) in models(&report).iter().zip(["a.p3d", "b.p3d", "c.p3d"]) {
        assert_eq!(
            (model.path.as_str(), model.class),
            (path, ObjectClass::Other)
        );
        assert_eq!((model.map.as_str(), model.size), ("", [0.0; 3]));
    }
    let objects = objects(&report, 3);
    assert_eq!(objects.len(), 3);
    assert!(objects.iter().all(|o| (o.min, o.max) == (place, place)));
    let gaps = [
        gap("a.p3d", GapReason::Unreadable),
        gap("b.p3d", GapReason::Missing),
        gap("c.p3d", GapReason::Unreadable),
    ];
    assert_eq!(report.gaps, gaps);
}

#[test]
fn an_object_keeps_the_games_number() {
    let place = at([10.0, 10.0, 0.0]);
    // Two alike, one of a model there is not, one that stands nowhere, and one further on.
    let mut world = Oprw {
        models: vec!["a.p3d"],
        ..Oprw::default()
    };
    world.objects = vec![
        (9, 0, place),
        (6, 7, place),
        (5, 0, place),
        (8, 0, at([f32::NAN, 10.0, 0.0])),
        (12, 0, at([20.0, 10.0, 0.0])),
    ];
    let install = Install::new(&world, Vec::new());
    let report = bake(&install, &Shelf::default());
    let objects = objects(&report, 1);
    let ids: Vec<_> = objects
        .iter()
        .map(|o| (o.id, o.transform.origin[0]))
        .collect();
    assert_eq!(ids, [(9, 10.0), (5, 10.0), (12, 20.0)]);
}

#[test]
fn an_object_that_stands_nowhere_is_left_out_and_counted() {
    let place = at([10.0, 10.0, 0.0]);
    let nowhere = at([f32::NAN, 10.0, 0.0]);
    let (install, shelf) = install(&[(7, place), (0, nowhere), (0, place)]);
    let report = bake(&install, &shelf);
    assert_eq!(objects(&report, 1).len(), 1);
    assert_eq!(report.left_out["objects"], 2);
}

#[test]
fn an_object_below_the_sea_is_marked() {
    let (install, shelf) = install(&[(2, at([0.0, 0.0, -4.5])), (2, at([0.0, 0.0, -3.5]))]);
    let objects = objects(&bake(&install, &shelf), 1);
    let under: Vec<bool> = objects.iter().map(Object::under_water).collect();
    assert_eq!(under, [true, false]);
}
