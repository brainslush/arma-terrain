use arma_terrain_bake::Report;
use arma_terrain_pack::{Shape, SharedPart, Wall, WallKind};
use arma_terrain_testkit::oprw::{Matrix, Oprw};
use arma_terrain_testkit::rap::Rap::{Class, Set};
use arma_terrain_testkit::rap::Val::T;

use crate::common::{at, rows, turned};
use crate::shelf::{model, Box3, Scene};

/// One object of one model, with a class of this `vehicleClass`, if any.
fn bake(
    map: &str,
    whole: Box3,
    pieces: &[Box3],
    place: Matrix,
    class: &'static str,
) -> (Vec<Wall>, Report) {
    let world = Oprw {
        objects: vec![(1, 0, place)],
        ..Oprw::default()
    };
    let scene = Scene::new(
        world,
        vec![("x.p3d", model(whole, &[("map", map)], pieces))],
    );
    if !class.is_empty() {
        let entries = vec![Set("model", T(r"\x.p3d")), Set("vehicleClass", T(class))];
        let vehicles = vec![
            Class("Building", "", vec![]),
            Class("Land_Mil_X", "Building", entries),
        ];
        let vehicles = vec![Class("CfgVehicles", "", vehicles)];
        scene.install.config(Vec::new(), vehicles);
    }
    let report = scene.bake(&[SharedPart::Walls]);
    (rows(&report, SharedPart::Walls), report)
}

#[test]
fn what_counts_as_a_wall() {
    let long = [8.0, 1.0, 2.0];
    let table = [
        ("", long, "Structures_Walls", Some((WallKind::Wall, true))),
        ("fence", long, "", Some((WallKind::Fence, false))),
        ("wall", [1.0, 1.0, 9.0], "", Some((WallKind::Wall, false))),
        ("hide", long, "", Some((WallKind::Other, false))),
        ("hide", [1.0, 8.0, 5.0], "", Some((WallKind::Other, false))),
        ("hide", [8.0, 3.0, 2.0], "", None),
        ("hide", [3.0, 0.5, 2.0], "", None),
        ("hide", [8.0, 1.0, 6.0], "", None),
        ("house", long, "", None),
    ];
    for (map, size, class, want) in table {
        let (found, _) = bake(map, ([0.0; 3], size), &[], at([50.0, 50.0, 0.0]), class);
        let found = found.first().map(|w| (w.kind, w.military));
        assert_eq!(found, want, "{map} {size:?} {class}");
    }
}

#[test]
fn a_walls_line_runs_along_its_longer_side() {
    let place = turned([100.0, 60.0, 5.0]);
    let whole = ([-4.0, 1.0, 0.0], [4.0, 2.0, 2.0]);
    let (found, _) = bake("wall", whole, &[], place, "");
    let want = Wall {
        shape: Shape::Line(vec![[97.0, 52.0], [97.0, 68.0]]),
        object: 0,
        kind: WallKind::Wall,
        width_m: 2.0,
        military: false,
    };
    assert_eq!(found, [want]);

    // The model's box is flat, so its solid pieces give the line.
    let flat = ([0.0; 3], [0.0; 3]);
    let pieces = [
        ([-1.0, -3.0, 0.0], [1.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [1.0, 3.0, 1.0]),
    ];
    let (found, _) = bake("wall", flat, &pieces, at([50.0, 50.0, 0.0]), "");
    assert_eq!(
        found[0].shape,
        Shape::Line(vec![[50.0, 47.0], [50.0, 53.0]])
    );
    assert_eq!(found[0].width_m, 2.0);
}

#[test]
fn a_wall_too_short_for_a_line_is_left_out_and_counted() {
    let post = ([0.0; 3], [0.05, 0.05, 2.0]);
    let (found, report) = bake("fence", post, &[], at([50.0, 50.0, 0.0]), "");
    assert_eq!(found, []);
    assert_eq!(report.left_out["walls"], 1);
}
