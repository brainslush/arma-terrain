use arma_terrain::{GameFiles, GamePath, RoadClass, TerrainError, World};
use proptest::prelude::*;
use tempfile::tempdir;

use arma_terrain_testkit::oprw::{Entry, Matrix, Oprw};
use arma_terrain_testkit::pbo::put;

const UNTURNED: Matrix = [
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, 0.0, 0.0],
];

fn world(file: &Oprw) -> World {
    World::parse(&file.bytes()).unwrap()
}

#[test]
fn spacing_is_the_world_width_over_the_samples() {
    let world = world(&Oprw {
        samples: [16, 8],
        cell_m: 32.0,
        heights: vec![-3.5, 7.0],
        ..Oprw::default()
    });
    assert_eq!(world.size_m(), 128.0);
    let heights = world.heights();
    assert_eq!((heights.cols(), heights.rows()), (16, 8));
    // Not the width of a cell, which a world without forest tells too.
    assert_eq!((heights.spacing_m(), world.cell_m()), (8.0, 32.0));
    assert!(world.forest().is_none());
    assert_eq!(heights.samples()[..3], [-3.5, 7.0, 0.0]);
    assert_eq!(heights.samples().len(), 128);
}

#[test]
fn objects_keep_rotation_and_scale_with_height_last() {
    let world = world(&Oprw {
        models: vec![r"A3\Shed.p3d"],
        // Turned to the east and twice as large; the game's order is east, up, north.
        objects: vec![(
            77,
            0,
            [
                [0.0, 0.0, -2.0],
                [0.0, 2.0, 0.0],
                [2.0, 0.0, 0.0],
                [100.0, 5.0, 200.0],
            ],
        )],
        ..Oprw::default()
    });
    let object = &world.objects()[0];
    assert_eq!((object.id, object.model), (77, Some(0)));
    assert_eq!(world.models()[0].as_str(), r"a3\shed.p3d");
    let placement = &object.placement;
    assert_eq!(placement.right, [0.0, -2.0, 0.0]);
    assert_eq!(placement.forward, [2.0, 0.0, 0.0]);
    assert_eq!(placement.up, [0.0, 0.0, 2.0]);
    assert_eq!(placement.origin, [100.0, 200.0, 5.0]);
}

#[test]
fn an_object_without_a_known_model_has_none() {
    let world = world(&Oprw {
        models: vec!["", "b.p3d"],
        objects: [0, 1, 2].map(|model| (model, model, UNTURNED)).to_vec(),
        ..Oprw::default()
    });
    let models: Vec<_> = world.objects().iter().map(|o| o.model).collect();
    assert_eq!(models, [None, Some(0), None]);
    assert_eq!(world.models().len(), 1);
}

#[test]
fn road_class_comes_from_the_file_name() {
    let line = vec![[1.0, 9.0, 2.0], [3.0, 9.0, 4.0]];
    let world = world(&Oprw {
        roads: vec![
            (r"a3\roads_f\Road_Path_6.p3d", line.clone()),
            (r"a3\path_f\bridge.p3d", line.clone()),
            (r"a3\road_dirt.p3d", line.clone()),
            ("a3/road_track.p3d", line),
            (r"a3\road.p3d", vec![[1.0, 9.0, 2.0]]),
        ],
        ..Oprw::default()
    });
    let classes: Vec<_> = world.roads().iter().map(|r| r.class).collect();
    let wanted = [
        RoadClass::Path,
        RoadClass::Main,
        RoadClass::Track,
        RoadClass::Track,
    ];
    assert_eq!(classes, wanted);
    let road = &world.roads()[0];
    assert_eq!(road.line, [[1.0, 2.0], [3.0, 4.0]]);
    assert_eq!(road.width_m, None);
}

#[test]
fn water_areas_have_at_least_three_corners() {
    let area = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]];
    let world = world(&Oprw {
        entries: vec![Entry::Water(area.clone()), Entry::Water(area[..2].to_vec())],
        ..Oprw::default()
    });
    assert_eq!(world.water(), [area]);
}

#[test]
fn forest_cells_lie_where_the_offsets_say() {
    let dense = [1.0, 1.0, 0.5, 1.5];
    let thin = [0.0, 0.0, 0.0, 3.9];
    // Cell 1 has two entries, cell 6 one; the rest are empty and start where the next does.
    let mut starts = [44; 16];
    starts[0] = 0;
    starts[1] = 0;
    starts[7..].fill(72);
    let mut file = Oprw {
        entry_starts: starts,
        entries: vec![Entry::Other, Entry::Forest(dense), Entry::Forest(thin)],
        ..Oprw::default()
    };
    let read = world(&file);
    let forest = read.forest().unwrap();
    assert_eq!(forest.cell_m(), 32.0);
    let cells = forest.cells();
    let places: Vec<_> = cells.iter().map(|c| (c.col, c.row, c.corners)).collect();
    assert_eq!(places, [(1, 0, dense), (2, 1, thin)]);
    assert_eq!([cells[0].dense(), cells[1].dense()], [true, false]);

    file.wrong_length = 4;
    assert!(world(&file).forest().is_none());
}

#[test]
fn an_unbinarised_world_is_refused_by_name() {
    let error = World::parse(b"8WVR\x04\0\0\0").unwrap_err();
    assert!(error.to_string().contains("8WVR"), "{error}");
}

#[test]
fn an_error_names_the_file_on_one_line() {
    let mut bytes = Oprw::default().bytes();
    bytes.truncate(300);
    let dir = tempdir().unwrap();
    put(dir.path(), "a.pbo", "isle", &[("isle.wrp", &bytes)]);
    let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
    let read = |name| World::read(&files, &GamePath::new(name).unwrap()).unwrap_err();
    let text = read(r"isle\isle.wrp").to_string();
    assert!(text.starts_with(r"isle\isle.wrp: "), "{text:?}");
    assert!(!text.contains(char::is_control), "{text:?}");
    assert!(!text.contains(".rs"), "{text:?}");
    assert!(matches!(read(r"isle\none.wrp"), TerrainError::Missing(_)));
}

#[test]
fn an_impossible_size_is_refused() {
    let mut bytes = Oprw::default().bytes();
    // The sample columns, after the magic, version, id and texture cells.
    bytes[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
    let world = World::parse(&bytes);
    assert!(matches!(world, Err(TerrainError::Unreadable { .. })));
}

proptest! {
    #[test]
    fn damaged_worlds_never_crash(
        cut in 0_usize..900,
        changes in proptest::collection::vec((0_usize..900, any::<u8>()), 0..4),
    ) {
        let mut bytes = Oprw {
            models: vec!["a.p3d"],
            objects: vec![(1, 0, UNTURNED)],
            roads: vec![("road.p3d", vec![[0.0; 3]; 2])],
            entries: vec![Entry::Forest([1.0; 4]), Entry::Water(vec![[0.0; 2]; 3])],
            ..Oprw::default()
        }
        .bytes();
        for (at, value) in changes {
            if let Some(byte) = bytes.get_mut(at) {
                *byte = value;
            }
        }
        let _ = World::parse(&bytes);
        bytes.truncate(cut);
        let _ = World::parse(&bytes);
    }
}
