//! The models of a map pack and their solid pieces.

use std::fs::File;
use std::sync::Arc;

use arma_terrain_pack::{
    read_models, read_solids, write_models, write_solids, Model, ObjectClass, PackError, Solid,
};
use arrow_array::{ArrayRef, Float32Array, RecordBatch, StringArray};
use parquet::arrow::ArrowWriter;
use parquet::file::metadata::KeyValue;
use proptest::prelude::*;

fn model(i: u16) -> Model {
    let classes = [
        ObjectClass::Tree,
        ObjectClass::Bush,
        ObjectClass::Rock,
        ObjectClass::Wall,
        ObjectClass::Building,
        ObjectClass::Other,
    ];
    Model {
        path: format!("a3/rocks/m{i}.p3d"),
        class: classes[usize::from(i) % 6],
        map: if i.is_multiple_of(2) {
            String::new()
        } else {
            "rock".into()
        },
        size: [f32::from(i), 2.0, 0.5],
    }
}

fn solid() -> impl Strategy<Value = Solid> {
    let number = -100.0_f32..100.0;
    (
        prop::collection::vec(prop::array::uniform4(number.clone()), 1..12),
        prop::array::uniform3(number),
        any::<bool>(),
    )
        .prop_map(|(planes, min, door)| Solid {
            planes,
            min,
            max: min.map(|v| v + 1.5),
            door,
        })
}

fn cube() -> Solid {
    Solid {
        planes: vec![[1.0, 0.0, 0.0, 1.0]; 6],
        min: [-1.0; 3],
        max: [1.0; 3],
        door: false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn solids_read_back_per_model(
        solids in prop::collection::vec(prop::collection::vec(solid(), 0..4), 0..20),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s");
        write_solids(&solids, &mut File::create(&path).unwrap()).unwrap();
        prop_assert_eq!(read_solids(&path, solids.len()).unwrap(), solids);
    }
}

#[test]
fn models_read_back_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m");
    let models: Vec<Model> = (0..12).map(model).collect();
    write_models(&models, &mut File::create(&path).unwrap()).unwrap();
    assert_eq!(read_models(&path).unwrap(), models);
}

#[test]
fn a_solid_of_an_unknown_model_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s");
    let solids = [vec![cube()], vec![], vec![cube()]];
    write_solids(&solids, &mut File::create(&path).unwrap()).unwrap();
    let read = read_solids(&path, 2);
    assert!(matches!(read, Err(PackError::BadRow { row: 1, .. })));
}

#[test]
fn a_plane_must_be_numbers() {
    let mut bad = cube();
    bad.planes[3][2] = f32::NAN;
    let no_planes = Solid {
        planes: Vec::new(),
        ..cube()
    };
    let turned = Solid {
        min: [2.0; 3],
        ..cube()
    };
    for solid in [bad, no_planes, turned] {
        let mut file = tempfile::tempfile().unwrap();
        let written = write_solids(&[vec![cube()], vec![cube(), solid]], &mut file);
        assert!(matches!(written, Err(PackError::BadRow { row: 2, .. })));
    }
}

#[test]
fn a_models_size_must_be_numbers() {
    let mut file = tempfile::tempfile().unwrap();
    for size in [f32::NAN, -1.0] {
        let bad = Model {
            size: [1.0, size, 1.0],
            ..model(1)
        };
        let written = write_models(&[model(0), bad], &mut file);
        assert!(matches!(written, Err(PackError::BadRow { row: 1, .. })));
    }
}

#[test]
fn columns_marked_otherwise_are_read_when_nothing_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m");
    for (class, good) in [(Some("tree"), true), (None, false)] {
        let text = |v| Arc::new(StringArray::from(vec![v])) as ArrayRef;
        let size = || Arc::new(Float32Array::from(vec![Some(1.0)])) as ArrayRef;
        let batch = RecordBatch::try_from_iter_with_nullable([
            ("path", text(Some("a.p3d")), true),
            ("class", text(class), true),
            ("map", text(Some("")), true),
            ("size_x", size(), true),
            ("size_y", size(), true),
            ("size_z", size(), true),
        ])
        .unwrap();
        let mut file =
            ArrowWriter::try_new(File::create(&path).unwrap(), batch.schema(), None).unwrap();
        let part = KeyValue::new("arma_terrain_part".to_owned(), "models 1".to_owned());
        file.append_key_value_metadata(part);
        file.write(&batch).unwrap();
        file.close().unwrap();
        assert_eq!(read_models(&path).is_ok(), good, "{class:?}");
    }
}
