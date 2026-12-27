use arma_terrain_bake::BakeError;
use arma_terrain_pack::{
    pbo_checksum, Forest, ForestDensity, GapReason, Heights, Road, RoadClass, Shape, SharedPart,
    Water, WaterKind,
};
use arma_terrain_testkit::oprw::{Entry, Oprw};
use arma_terrain_testkit::rap::Rap::Set;
use arma_terrain_testkit::rap::Val::{F, T};
use arma_terrain_testkit::shape::{dbf, shp};

use crate::common::{file, gap, rows, Install};

const GROUND: [SharedPart; 4] = [
    SharedPart::Heights,
    SharedPart::Roads,
    SharedPart::Forest,
    SharedPart::Water,
];

#[test]
fn a_bare_world_gives_a_pack_with_every_wanted_part() {
    let install = Install::new(&Oprw::default(), Vec::new());
    let report = install.bake(&GROUND);
    assert_eq!(report.built, GROUND);
    assert_eq!(report.kept, []);
    assert_eq!(report.gaps, []);
    assert!(report.no_forest_grid);
    let version = pbo_checksum(&install.path("game/world.pbo")).unwrap();
    assert_eq!(report.terrain.version(), version);
    assert_eq!(report.terrain.display_name(), "The Isle");
    let folder = install.path("packs").join("isle").join(version.to_string());
    assert_eq!(report.folder, folder);
    assert_eq!(rows::<Road>(&report, SharedPart::Roads), []);
    assert_eq!(rows::<Forest>(&report, SharedPart::Forest), []);
    assert_eq!(rows::<Water>(&report, SharedPart::Water), []);
}

#[test]
fn heights_are_those_of_the_world_file() {
    let world = Oprw {
        heights: vec![-3.0, 1.5, 2.0, 40.0],
        ..Oprw::default()
    };
    let install = Install::new(&world, vec![Set("elevationOffset", F(100.0))]);
    let report = install.bake(&[SharedPart::Heights]);
    let heights = Heights::read(&file(&report, SharedPart::Heights)).unwrap();
    assert_eq!((heights.cols(), heights.rows()), (4, 4));
    assert_eq!(heights.samples()[..5], [-3.0, 1.5, 2.0, 40.0, 0.0]);
}

/// A world with one road of its own, and a config that names a shapefile.
fn with_roads() -> Install {
    let world = Oprw {
        roads: vec![("path.p3d", vec![[1.0, 0.0, 2.0], [3.0, 0.0, 4.0]])],
        ..Oprw::default()
    };
    Install::new(&world, vec![Set("newRoadsShape", T(r"\isle_r\roads.shp"))])
}

#[test]
fn roads_come_from_the_shapefile_and_the_world_file() {
    let install = with_roads();
    let shape = shp(&[&[&[[10.0, 10.0], [20.0, 10.0]]]]);
    let library = b"class RoadTypesLibrary { class Road0001 { width = 10; map = \"track\"; }; };";
    let files: [(&str, &[u8]); 3] = [
        ("roads.shp", &shape),
        ("roads.dbf", &dbf(&[Some("1")])),
        ("roadslib.cfg", library),
    ];
    install.put("game/roads.pbo", "isle_r", &files);
    let report = install.bake(&[SharedPart::Roads]);
    assert_eq!(report.gaps, []);
    let roads: Vec<Road> = rows(&report, SharedPart::Roads);
    let line = |a, b| Shape::Line(vec![a, b]);
    assert_eq!(roads[0].shape, line([10.0, 10.0], [20.0, 10.0]));
    assert_eq!((roads[0].class, roads[0].width_m), (RoadClass::Track, 10.0));
    assert_eq!(roads[1].shape, line([1.0, 2.0], [3.0, 4.0]));
    assert_eq!(roads[1].width_m, 0.0);
    assert_eq!(roads.len(), 2);
}

#[test]
fn a_road_file_that_cannot_be_used_is_a_gap() {
    let install = with_roads();
    let report = install.bake(&[SharedPart::Roads]);
    let missing = |name| gap(name, GapReason::Missing);
    let [table, library] = [
        missing(r"isle_r\roads.dbf"),
        missing(r"isle_r\roadslib.cfg"),
    ];
    let shape = missing(r"isle_r\roads.shp");
    assert_eq!(report.gaps, [table.clone(), shape, library.clone()]);

    let install = with_roads();
    install.put("game/roads.pbo", "isle_r", &[("roads.shp", b"nothing")]);
    let report = install.bake(&[SharedPart::Roads]);
    let shape = gap(r"isle_r\roads.shp", GapReason::Unreadable);
    assert_eq!(report.gaps, [table, shape, library]);
    assert_eq!(rows::<Road>(&report, SharedPart::Roads).len(), 1);

    let install = with_roads();
    let shape = shp(&[&[&[[10.0, 10.0], [20.0, 10.0]]]]);
    let files: [(&str, &[u8]); 3] = [
        ("roads.shp", &shape),
        ("roads.dbf", b"nothing"),
        ("roadslib.cfg", b""),
    ];
    install.put("game/roads.pbo", "isle_r", &files);
    let report = install.bake(&[SharedPart::Roads]);
    let table = gap(r"isle_r\roads.dbf", GapReason::Unreadable);
    assert_eq!(report.gaps, [table]);
    assert_eq!(rows::<Road>(&report, SharedPart::Roads).len(), 2);
}

/// The forest of 4 by 4 cells, 32 m wide: `#` dense, `+` sparse, north first.
fn forest(map: [&str; 4]) -> Vec<Forest> {
    let mut world = Oprw::default();
    let cells = map.iter().rev().flat_map(|row| row.chars());
    for (i, cell) in cells.enumerate() {
        world.entry_starts[i] = u32::try_from(world.entries.len() * 28).unwrap();
        let density = match cell {
            '#' => 2.0,
            '+' => 0.5,
            _ => continue,
        };
        world.entries.push(Entry::Forest([density; 4]));
    }
    let install = Install::new(&world, Vec::new());
    let report = install.bake(&[SharedPart::Forest]);
    assert!(!report.no_forest_grid);
    rows(&report, SharedPart::Forest)
}

fn area(rings: &[&[[f32; 2]]]) -> Shape {
    let metres = |p: &[f32; 2]| p.map(|v| v * 32.0);
    let ring = |r: &&[[f32; 2]]| r.iter().map(metres).collect();
    Shape::Area(rings.iter().map(ring).collect())
}

#[test]
fn forest_cells_of_one_density_become_one_area() {
    let ring = forest(["....", "###.", "#.#.", "###."]);
    let outside: &[[f32; 2]] = &[[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0]];
    let hole: &[[f32; 2]] = &[[1.0, 1.0], [1.0, 2.0], [2.0, 2.0], [2.0, 1.0]];
    assert_eq!(ring.len(), 1);
    assert_eq!(ring[0].shape, area(&[outside, hole]));

    let square =
        |x: f32, y: f32| area(&[&[[x, y], [x + 1.0, y], [x + 1.0, y + 1.0], [x, y + 1.0]]]);
    let corner = forest(["....", "....", ".#..", "#+.."]);
    let shapes: Vec<(Shape, ForestDensity)> =
        corner.into_iter().map(|f| (f.shape, f.density)).collect();
    let dense = ForestDensity::Dense;
    let want = [
        (square(0.0, 0.0), dense),
        (square(1.0, 0.0), ForestDensity::Sparse),
        (square(1.0, 1.0), dense),
    ];
    assert_eq!(shapes.len(), 3);
    assert!(want.iter().all(|w| shapes.contains(w)), "{shapes:?}");
}

#[test]
fn a_hole_that_meets_the_outside_at_a_corner_stays_a_hole() {
    let forest = forest(["##..", "#.#.", "###.", "...."]);
    let [row] = &forest[..] else {
        panic!("one area, not {forest:?}");
    };
    let Shape::Area(rings) = &row.shape else {
        panic!("an area");
    };
    assert_eq!(rings.iter().map(Vec::len).collect::<Vec<_>>(), [6, 4]);
}

#[test]
fn water_is_of_unknown_kind() {
    let pond = vec![[1.0, 1.0], [9.0, 1.0], [9.0, 9.0]];
    let world = Oprw {
        entries: vec![
            Entry::Water(pond.clone()),
            Entry::Water(vec![[1.0, 1.0], [2.0, 2.0], [1.0, 1.0]]),
        ],
        ..Oprw::default()
    };
    let install = Install::new(&world, Vec::new());
    let report = install.bake(&[SharedPart::Water]);
    let water: Vec<Water> = rows(&report, SharedPart::Water);
    let want = Water {
        shape: Shape::Area(vec![pond]),
        kind: WaterKind::Unknown,
    };
    assert_eq!(water, [want]);
    assert_eq!(report.left_out["water"], 1);
}

#[test]
fn an_unknown_world_lists_the_known_ones() {
    let install = Install::new(&Oprw::default(), Vec::new());
    let files = install.files(&["game"]);
    let request = arma_terrain_bake::Request {
        files: &files,
        models: &files,
        world: "Atlantis",
        packs: &install.path("packs"),
        parts: &GROUND,
        tool: "test 1",
    };
    let failed = arma_terrain_bake::bake(&request, &mut |_| {});
    assert!(matches!(failed, Err(BakeError::NoWorld { worlds, .. }) if worlds == ["Isle"]));
    assert!(!install.path("packs").exists());
}

#[test]
fn rocks_cannot_be_baked_yet() {
    let install = Install::new(&Oprw::default(), Vec::new());
    let failed = install.try_bake(&[SharedPart::Heights, SharedPart::Rocks]);
    let rocks = SharedPart::Rocks;
    assert!(matches!(failed, Err(BakeError::NotBuildable(p)) if p == rocks));
}
