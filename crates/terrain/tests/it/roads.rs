use arma_terrain::{read_roads, GameFiles, GamePath, Road, RoadClass, TerrainError};
use proptest::prelude::*;
use tempfile::tempdir;

use arma_terrain_testkit::pbo::put;
use arma_terrain_testkit::shape::{dbf, shp};

const WORLD_M: f32 = 8192.0;
const LINE: &[[f64; 2]] = &[[10.0, 20.0], [30.0, 40.0]];

fn read(files: &[(&str, &[u8])]) -> Result<Vec<Road>, TerrainError> {
    let dir = tempdir().unwrap();
    put(dir.path(), "a.pbo", "isle", files);
    let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
    let found = read_roads(&files, &GamePath::new(r"isle\roads.shp").unwrap(), WORLD_M)?;
    Ok(found.roads)
}

#[test]
fn the_road_library_gives_class_and_width() {
    let library = br#"class RoadTypesLibrary
{
    class Road0001 { width = 14; map = "main road"; };
    class Road0002
    {
        width = 7.5; // width = 3;
        map = "Track";
    };
    class road0003 { map = "trail"; };
    class Road0004 { map = "path"; width = 0; };
};"#;
    let shape = shp(&[
        &[LINE, LINE],
        &[LINE],
        &[LINE],
        &[LINE],
        &[LINE],
        &[],
        &[&[[1.0, 1.0]]],
        &[LINE],
    ]);
    let ids = ["1", "2", "3", "4", "9", "1", "1"].map(Some);
    let table = dbf(&[&ids[..], &[None]].concat());
    let roads = read(&[
        ("roads.shp", &shape),
        ("roads.dbf", &table),
        ("roadslib.cfg", library),
    ])
    .unwrap();
    let kinds: Vec<_> = roads.iter().map(|r| (r.class, r.width_m)).collect();
    let wanted = [
        (RoadClass::Main, Some(14.0)),
        (RoadClass::Main, Some(14.0)),
        (RoadClass::Track, Some(7.5)),
        (RoadClass::Path, None),
        (RoadClass::Path, None),
        // Not in the library.
        (RoadClass::Main, None),
    ];
    assert_eq!(kinds, wanted);
    assert_eq!(roads[0].line, [[10.0, 20.0], [30.0, 40.0]]);
}

#[test]
fn without_a_library_roads_are_main_and_have_no_width() {
    let shape = shp(&[&[LINE]]);
    let table = dbf(&[Some("2")]);
    for files in [
        &[("roads.shp", &*shape)][..],
        &[("roads.shp", &shape), ("roads.dbf", &table)],
    ] {
        let roads = read(files).unwrap();
        assert_eq!(roads.len(), 1);
        assert_eq!((roads[0].class, roads[0].width_m), (RoadClass::Main, None));
    }
    assert_eq!(read(&[("other", b"")]).unwrap(), []);
}

#[test]
fn shifted_roads_are_moved_back() {
    let start = |x, y| {
        let shape = shp(&[&[&[[x, y], [x + 1.0, y]]]]);
        read(&[("roads.shp", &shape)]).map(|roads| roads[0].line[0])
    };
    assert_eq!(start(200_100.0, 5.0).unwrap(), [100.0, 5.0]);
    assert_eq!(start(-100.0, 8292.0).unwrap(), [-100.0, 8292.0]);
    for (x, y) in [
        (50_000.0, 5.0),
        (5.0, 8300.0),
        (5.0, -101.0),
        (5.0, f64::NAN),
    ] {
        let roads = start(x, y);
        assert!(
            matches!(roads, Err(TerrainError::Unreadable { .. })),
            "{x} {y}"
        );
    }
}

proptest! {
    #[test]
    fn random_road_files_never_crash(
        shape in proptest::collection::vec(any::<u8>(), 0..150),
        table in proptest::collection::vec(any::<u8>(), 0..100),
        library in proptest::collection::vec(any::<u8>(), 0..50),
    ) {
        let with_head = [&shp(&[]), &*shape].concat();
        for shape in [shape, with_head, shp(&[&[LINE]])] {
            let _ = read(&[("roads.shp", &shape), ("roads.dbf", &table), ("roadslib.cfg", &library)]);
        }
    }
}
