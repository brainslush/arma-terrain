//! The placed objects of a map pack.

#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]

use std::fs::File;
use std::path::PathBuf;

use arma_terrain_pack::{Area, Object, Objects, PackError, Transform};
use arrow_array::cast::AsArray;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use proptest::prelude::*;
use tempfile::TempDir;

/// An object of model 0 at `x`, `y` with a box of `half` metres to each side.
fn object(x: f32, y: f32, half: f32) -> Object {
    Object {
        id: 0,
        model: 0,
        transform: Transform {
            x: [1.0, 0.0, 0.0],
            y: [0.0, 1.0, 0.0],
            z: [0.0, 0.0, 1.0],
            origin: [x, y, 3.0],
        },
        min: [x - half, y - half, 2.0],
        max: [x + half, y + half, 4.0],
    }
}

fn written(objects: &Objects) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("o");
    objects.write(&mut File::create(&path).unwrap()).unwrap();
    (dir, path)
}

#[test]
fn a_model_point_lands_where_the_frame_says() {
    // Turned 90 degrees clockwise and scaled by 2: forward is east, right is south.
    let transform = Transform {
        x: [0.0, -2.0, 0.0],
        y: [2.0, 0.0, 0.0],
        z: [0.0, 0.0, 2.0],
        origin: [100.0, 200.0, 5.0],
    };
    for (model, world) in [
        ([0.0, 1.0, 0.0], [102.0, 200.0, 5.0]),
        ([1.0, 0.0, 0.0], [100.0, 198.0, 5.0]),
        ([0.0, 0.0, 1.0], [100.0, 200.0, 7.0]),
    ] {
        assert_eq!(transform.apply(model), world);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn an_objects_number_is_its_row(
        placed in prop::collection::vec((-600.0_f32..3000.0, -600.0_f32..3000.0, 0.1_f32..700.0), 0..60),
        x in -600.0_f32..3000.0,
        y in -600.0_f32..3000.0,
        side in 0.0_f32..900.0,
    ) {
        // The game's numbers follow no order of ours.
        let list = (0_u32..).zip(&placed).map(|(i, (x, y, half))| Object {
            id: 900 - i * 7,
            ..object(*x, *y, *half)
        });
        let list = list.collect();
        let objects = Objects::new(list, 1).unwrap();
        let (_dir, path) = written(&objects);
        let all = Objects::read(&path, 1).unwrap();
        prop_assert_eq!(&all, &objects);

        let area = Area::new(x, y, x + side, y + side).unwrap();
        let found = Objects::read_area(&path, 1, &area).unwrap();
        let touching: Vec<(u32, Object)> = (0..)
            .zip(all.as_slice().iter().cloned())
            .filter(|(_, o)| {
                o.min[0] <= x + side && o.max[0] >= x && o.min[1] <= y + side && o.max[1] >= y
            })
            .collect();
        prop_assert_eq!(found, touching);
    }
}

#[test]
fn an_object_reaching_in_from_outside_is_found() {
    // Enough objects for several row groups, so that groups are skipped.
    let mut list = vec![object(1300.0, 100.0, 600.0)];
    for block in [100.0, 1300.0, 2400.0] {
        list.extend((0..70_000).map(|_| object(block, 100.0, 1.0)));
    }
    let long = list[0].clone();
    let objects = Objects::new(list, 1).unwrap();
    let (_dir, path) = written(&objects);
    let area = Area::new(750.0, 90.0, 760.0, 110.0).unwrap();
    let found = Objects::read_area(&path, 1, &area).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].1, long);
    assert_eq!(objects.as_slice()[found[0].0 as usize], long);
}

#[test]
fn an_object_is_under_water_when_its_top_is_below_the_sea() {
    let cases = [(-0.1, true), (0.0, false), (0.1, false)];
    let list: Vec<Object> = cases
        .iter()
        .map(|(top, _)| {
            let mut placed = object(0.0, 0.0, 1.0);
            placed.min[2] = -1.0;
            placed.max[2] = *top;
            placed
        })
        .collect();
    let want = cases.map(|(_, under)| under);
    assert_eq!(
        list.iter().map(Object::under_water).collect::<Vec<_>>(),
        want
    );

    // The file says the same, for readers without this crate.
    let (_dir, path) = written(&Objects::new(list, 1).unwrap());
    let file = ParquetRecordBatchReaderBuilder::try_new(File::open(path).unwrap()).unwrap();
    let batch = file.build().unwrap().next().unwrap().unwrap();
    let stored = batch.column_by_name("under_water").unwrap().as_boolean();
    assert_eq!(stored.iter().map(Option::unwrap).collect::<Vec<_>>(), want);
}

#[test]
fn an_object_of_an_unknown_model_is_an_error() {
    let mut second = object(0.0, 0.0, 1.0);
    second.model = 1;
    let list = vec![object(0.0, 0.0, 1.0), second];
    let made = Objects::new(list.clone(), 1);
    assert!(matches!(made, Err(PackError::BadRow { row: 1, .. })));

    let (_dir, path) = written(&Objects::new(list, 2).unwrap());
    let read = Objects::read(&path, 1);
    assert!(matches!(read, Err(PackError::BadRow { row: 1, .. })));
}

#[test]
fn a_position_must_be_a_number() {
    let good = || object(0.0, 0.0, 1.0);
    let mut nowhere = good();
    nowhere.transform.origin[1] = f32::NAN;
    let mut endless = good();
    endless.transform.z[2] = f32::INFINITY;
    let mut turned = good();
    turned.max[0] = -5.0;
    for bad in [nowhere, endless, turned] {
        let made = Objects::new(vec![good(), bad], 1);
        assert!(matches!(made, Err(PackError::BadRow { row: 1, .. })));
    }
}
