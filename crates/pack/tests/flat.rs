//! The flat shapes and the icons of a map pack.

#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]

use std::fs::File;
use std::path::Path;

use arma_terrain_pack::{
    read_icons, write_icons, Area, Building, BuildingKind, FlatPart, Forest, Icon, PackError,
    Place, PlaceKind, Road, RoadClass, Rock, RockArea, Shape, Wall, WallKind, Water, WaterKind,
};
use parquet::file::reader::{FileReader, SerializedFileReader};
use proptest::prelude::*;

fn square(x: f32, y: f32, side: f32) -> Shape {
    let ring = |from: f32, to: f32| {
        vec![
            [x + from, y + from],
            [x + to, y + from],
            [x + to, y + to],
            [x + from, y + to],
        ]
    };
    Shape::Area(vec![ring(0.0, side), ring(side * 0.25, side * 0.5)])
}

fn line(x: f32, y: f32) -> Shape {
    Shape::Line(vec![[x, y], [x + 0.1, y + 7.3], [x - 20.0, y]])
}

fn building(shape: Shape) -> Building {
    Building {
        shape,
        object: 7,
        height_m: 6.5,
        kind: BuildingKind::Religious,
        floors: 2,
        enterable: true,
    }
}

fn place(shape: Shape, kind: PlaceKind) -> Place {
    Place {
        shape,
        kind,
        name: "Ágia Marína".into(),
        detail: "NameVillage".into(),
        size: [200.0, 150.0],
        angle: 45.0,
    }
}

fn round_trip<T: FlatPart + PartialEq + std::fmt::Debug + Clone>(rows: &[T]) -> serde_json::Value {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(T::NAME);
    T::write(rows, &mut File::create(&path).unwrap()).unwrap();
    assert_eq!(T::read(&path).unwrap(), rows, "{}", T::NAME);
    geo(&path)
}

/// The file's GeoParquet metadata.
fn geo(path: &Path) -> serde_json::Value {
    let reader = SerializedFileReader::new(File::open(path).unwrap()).unwrap();
    let pairs = reader.metadata().file_metadata().key_value_metadata();
    let pair = pairs.unwrap().iter().find(|p| p.key == "geo").unwrap();
    serde_json::from_str(pair.value.as_ref().unwrap()).unwrap()
}

#[test]
fn each_flat_part_reads_back() {
    round_trip(&[building(square(10.5, 20.0, 8.0))]);
    let road = |shape, class| Road {
        shape,
        class,
        width_m: 7.5,
    };
    round_trip(&[
        road(line(0.0, 0.0), RoadClass::Main),
        road(square(0.0, 600.0, 30.0), RoadClass::Track),
        Road {
            width_m: 0.0,
            ..road(line(0.0, 1200.0), RoadClass::Path)
        },
    ]);
    round_trip(&[
        Forest {
            shape: square(0.0, 0.0, 32.0),
            corners: [0.0, 0.25, 0.5, 0.75],
        },
        Forest {
            shape: square(600.0, 0.0, 32.0),
            corners: [1.0, 2.0, 3.0, 4.0],
        },
    ]);
    round_trip(&[
        Water {
            shape: square(0.0, 0.0, 50.0),
            kind: WaterKind::Pond,
        },
        Water {
            shape: square(600.0, 0.0, 50.0),
            kind: WaterKind::River,
        },
        Water {
            shape: square(1200.0, 0.0, 50.0),
            kind: WaterKind::Unknown,
        },
    ]);
    round_trip(&[
        place(Shape::Point([100.0, 100.0]), PlaceKind::Location),
        place(line(700.0, 100.0), PlaceKind::TaxiIn),
        place(square(1100.0, 100.0, 80.0), PlaceKind::Runway),
    ]);
    round_trip(&[Wall {
        shape: line(5.0, 5.0),
        object: 3,
        kind: WallKind::Fortification,
        width_m: 1.2,
        military: true,
    }]);
    let ring = vec![[5.0, 5.0], [17.0, 5.0], [17.0, 9.0], [5.0, 9.0]];
    round_trip(&[
        Rock {
            shape: Shape::Area(vec![ring.clone()]),
            rocks: 31,
            cut_m: 1.0,
            edges: vec![7, 7, 9, 12],
        },
        Rock {
            shape: Shape::Area(vec![ring[..3].to_vec()]),
            rocks: 1,
            cut_m: 0.25,
            edges: vec![3, 3, 4],
        },
    ]);
    round_trip(&[RockArea {
        shape: Shape::Area(vec![ring]),
        rocks: 31,
    }]);
}

#[test]
fn shapes_are_geoparquet() {
    let geo = round_trip(&[
        place(Shape::Point([100.0, 100.0]), PlaceKind::Icon),
        place(square(1100.0, 100.0, 80.0), PlaceKind::Bridge),
    ]);
    let side = |s: &str| serde_json::json!(["bbox", s]);
    assert_eq!(
        geo,
        serde_json::json!({
            "version": "1.1.0",
            "primary_column": "geometry",
            "columns": {"geometry": {
                "encoding": "WKB",
                "geometry_types": ["Point", "Polygon"],
                "crs": null,
                "covering": {"bbox": {
                    "xmin": side("xmin"), "ymin": side("ymin"),
                    "xmax": side("xmax"), "ymax": side("ymax"),
                }},
            }},
        })
    );
}

#[test]
fn a_shape_reaching_into_the_area_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b");
    let long = building(square(2000.0, 0.0, 900.0));
    // Enough rows for several row groups, so that groups are skipped.
    let mut rows = vec![long.clone()];
    for y in [0.0, 1000.0, 5000.0] {
        rows.extend((0..20_000).map(|_| building(square(0.0, y, 10.0))));
    }
    Building::write(&rows, &mut File::create(&path).unwrap()).unwrap();
    let area = Area::new(2890.0, 890.0, 4000.0, 4000.0).unwrap();
    assert_eq!(Building::read_area(&path, &area).unwrap(), [long]);
}

#[test]
fn a_line_needs_two_points_and_a_ring_three() {
    let corner = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
    let closed = [corner.to_vec(), vec![corner[0]]].concat();
    let ring = |points: &[[f32; 2]]| Shape::Area(vec![points.to_vec()]);
    let place = |shape| place(shape, PlaceKind::Location);
    let cases = [
        (Shape::Line(corner[..2].to_vec()), true),
        (Shape::Line(corner[..1].to_vec()), false),
        (ring(&corner), true),
        (ring(&corner[..2]), false),
        (ring(&closed), false),
        (Shape::Area(Vec::new()), false),
        (Shape::Point([f32::NAN, 0.0]), false),
    ];
    for (shape, good) in cases {
        let mut file = tempfile::tempfile().unwrap();
        let rows = [place(Shape::Point([0.0, 0.0])), place(shape.clone())];
        match Place::write(&rows, &mut file) {
            Ok(()) => assert!(good, "{shape:?}"),
            Err(PackError::BadRow { row: 1, .. }) => assert!(!good, "{shape:?}"),
            Err(other) => panic!("{shape:?}: {other}"),
        }
    }
    // A building without an area has no footprint.
    let mut file = tempfile::tempfile().unwrap();
    assert!(Building::write(&[building(line(0.0, 0.0))], &mut file).is_err());
}

#[test]
fn a_rock_has_one_ring_and_an_object_for_each_edge() {
    let ring = vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
    let hole = vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0]];
    let cases = [
        (vec![ring.clone()], 4, true),
        (vec![ring.clone()], 3, false),
        (vec![ring.clone()], 5, false),
        (vec![ring, hole], 4, false),
    ];
    let area = |rings: &[Vec<[f32; 2]>]| RockArea {
        shape: Shape::Area(rings.to_vec()),
        rocks: 1,
    };
    assert_eq!(area(&cases[0].0).fault(), None);
    assert!(area(&cases[3].0).fault().is_some());
    for (rings, edges, good) in cases {
        let rock = Rock {
            shape: Shape::Area(rings),
            rocks: 1,
            cut_m: 1.0,
            edges: vec![0; edges],
        };
        assert_eq!(rock.fault().is_none(), good, "{edges} edges");
    }
}

#[test]
fn icons_read_back() {
    let icons = [
        Icon {
            name: "church".into(),
            png: b"\x89PNG and so on".to_vec(),
        },
        Icon {
            name: "hill".into(),
            png: Vec::new(),
        },
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("i");
    write_icons(&icons, &mut File::create(&path).unwrap()).unwrap();
    assert_eq!(read_icons(&path).unwrap(), icons);
}

fn any_shape() -> impl Strategy<Value = Shape> {
    let point = || prop::array::uniform2(-1000.0_f32..40_000.0);
    let ring = prop::collection::vec(point(), 3..8)
        .prop_filter("a ring is given open", |r| r.first() != r.last());
    prop_oneof![
        point().prop_map(Shape::Point),
        prop::collection::vec(point(), 2..8).prop_map(Shape::Line),
        prop::collection::vec(ring, 1..4).prop_map(Shape::Area),
    ]
}

proptest! {
    #[test]
    fn a_shape_reads_back_from_wkb(shape in any_shape()) {
        prop_assert_eq!(Shape::from_wkb(&shape.to_wkb()).unwrap(), shape);
    }

    #[test]
    fn no_bytes_make_the_shape_parser_panic(
        shape in any_shape(),
        cut in 0_usize..300,
        at in 0_usize..300,
        to: u8,
    ) {
        let mut bytes = shape.to_wkb();
        let len = bytes.len();
        bytes[at % len] = to;
        let _ = Shape::from_wkb(&bytes);
        bytes.truncate(cut);
        let _ = Shape::from_wkb(&bytes);
    }
}
