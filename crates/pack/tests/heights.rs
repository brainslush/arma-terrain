//! The height grid of a map pack.

#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]

use std::fs::{self, File};
use std::path::Path;
use std::sync::Arc;

use arma_terrain_pack::{Area, Heights, Object, Objects, PackError, Transform};
use arrow_array::{Float32Array, RecordBatch};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::file::metadata::{FileMetaData, KeyValue, ParquetMetaData, ParquetMetaDataWriter};
use parquet::file::reader::{FileReader, SerializedFileReader};
use proptest::prelude::*;

/// A grid whose samples are all different: 1000 a row, 1 a column.
fn grid(cols: u32, rows: u32, spacing: f32) -> Heights {
    let samples = (0..rows)
        .flat_map(|r| (0..cols).map(move |c| f32::from(u16::try_from(r * 200 + c).unwrap()) - 50.5))
        .collect();
    Heights::new(cols, rows, spacing, samples).unwrap()
}

fn write(heights: &Heights, path: &Path) {
    heights.write(&mut File::create(path).unwrap()).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn heights_read_back_as_written(cols in 2_u32..200, rows in 2_u32..200, spacing in 1.0_f32..30.0) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h");
        let heights = grid(cols, rows, spacing);
        write(&heights, &path);
        prop_assert_eq!(Heights::read(&path).unwrap(), heights);
    }

    #[test]
    fn a_window_holds_every_sample_the_area_touches(
        cols in 2_u32..200,
        rows in 2_u32..200,
        x0 in -500.0_f32..2000.0,
        y0 in -500.0_f32..2000.0,
        w in 0.0_f32..1500.0,
        h in 0.0_f32..1500.0,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h");
        let heights = grid(cols, rows, 8.0);
        write(&heights, &path);
        let window = Heights::read_area(&path, &Area::new(x0, y0, x0 + w, y0 + h).unwrap()).unwrap();

        // The samples round every point of the area, so that heights between them can be worked out.
        let touched = |from: f32, to: f32, n: u32| -> Vec<u32> {
            (0..n)
                .filter(|i| {
                    let at = f32::from(u16::try_from(*i).unwrap()) * 8.0;
                    let end = f32::from(u16::try_from(n - 1).unwrap()) * 8.0;
                    to >= 0.0 && from <= end && at > from - 8.0 && at < to + 8.0
                })
                .collect()
        };
        let (across, up) = (touched(x0, x0 + w, cols), touched(y0, y0 + h, rows));
        if across.is_empty() || up.is_empty() {
            prop_assert!(window.samples().is_empty());
        } else {
            prop_assert_eq!((window.col0(), window.row0()), (across[0], up[0]));
            let want: Vec<f32> = up
                .iter()
                .flat_map(|r| across.iter().map(move |c| (r * cols + c) as usize))
                .map(|i| heights.samples()[i])
                .collect();
            prop_assert_eq!(window.samples(), want);
            prop_assert_eq!(window.cols() as usize, across.len());
            prop_assert_eq!(window.rows() as usize, up.len());
        }
    }
}

#[test]
fn a_cut_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h");
    write(&grid(150, 150, 8.0), &path);
    let whole = fs::read(&path).unwrap();
    for len in (0..whole.len()).step_by(whole.len() / 50) {
        fs::write(&path, &whole[..len]).unwrap();
        let read = Heights::read(&path);
        assert!(
            matches!(read, Err(PackError::Invalid { .. })),
            "{len} bytes"
        );
    }
}

#[test]
fn a_height_must_be_a_number() {
    for bad in [f32::NAN, f32::INFINITY] {
        let made = Heights::new(2, 2, 8.0, vec![0.0, 1.0, bad, 3.0]);
        assert!(matches!(made, Err(PackError::BadRow { row: 2, .. })));
    }
}

#[test]
fn a_grid_must_fit_its_sides() {
    for (cols, rows, spacing, samples) in [
        (3, 2, 8.0, 5),
        (1, 4, 8.0, 4),
        (2, 2, 0.0, 4),
        (2, 2, f32::NAN, 4),
        (u32::MAX, u32::MAX, 8.0, 1),
    ] {
        assert!(Heights::new(cols, rows, spacing, vec![0.0; samples]).is_err());
    }
}

#[test]
fn an_area_must_be_a_box_of_numbers() {
    assert!(Area::new(0.0, 0.0, 0.0, 0.0).is_ok());
    assert!(Area::new(1.0, 0.0, 0.0, 1.0).is_err());
    assert!(Area::new(0.0, 1.0, 1.0, 0.0).is_err());
    assert!(Area::new(f32::NAN, 0.0, 1.0, 1.0).is_err());
    assert!(Area::new(0.0, 0.0, f32::INFINITY, 1.0).is_err());
}

/// Rewrites a Parquet file's own description: the rows of its groups and its metadata.
fn lie(path: &Path, groups: &[i64], pairs: &[(&str, &str)]) {
    let bytes = fs::read(path).unwrap();
    let metadata = SerializedFileReader::new(File::open(path).unwrap())
        .unwrap()
        .metadata()
        .clone();
    let old = metadata.file_metadata();
    let mut known: Vec<KeyValue> = old.key_value_metadata().unwrap().clone();
    for (key, value) in pairs {
        known.retain(|k| k.key != *key);
        known.push(KeyValue::new((*key).to_owned(), (*value).to_owned()));
    }
    let group = metadata.row_group(0);
    let groups: Vec<_> = groups
        .iter()
        .map(|n| {
            group
                .clone()
                .into_builder()
                .set_num_rows(*n)
                .build()
                .unwrap()
        })
        .collect();
    let rows = groups
        .iter()
        .fold(0_i64, |n, g| n.saturating_add(g.num_rows()));
    let file = FileMetaData::new(
        old.version(),
        rows,
        None,
        Some(known),
        old.schema_descr_ptr(),
        old.column_orders().cloned(),
    );
    let lying = ParquetMetaData::new(file, groups);
    let end = bytes.len() - 8;
    let size = u32::from_le_bytes(bytes[end..end + 4].try_into().unwrap());
    let mut out = bytes[..end - size as usize].to_vec();
    ParquetMetaDataWriter::new(&mut out, &lying)
        .finish()
        .unwrap();
    fs::write(path, out).unwrap();
}

#[test]
fn a_file_that_lies_about_its_rows_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let area = Area::new(0.0, 0.0, 10.0, 10.0).unwrap();
    for side in [1_i64 << 31, 1 << 18, 1 << 14] {
        let path = dir.path().join("h");
        write(&grid(16, 16, 8.0), &path);
        let text = side.to_string();
        lie(
            &path,
            &[side * side],
            &[("cols", &text), ("rows", &text), ("block_cells", "1")],
        );
        assert!(Heights::read(&path).is_err(), "{side}");
        assert!(Heights::read_area(&path, &area).is_err(), "{side}");
    }
    for groups in [&[i64::MAX][..], &[1 << 28], &[-1]] {
        let path = dir.path().join("o");
        let one = Object {
            id: 0,
            model: 0,
            transform: Transform {
                x: [1.0, 0.0, 0.0],
                y: [0.0, 1.0, 0.0],
                z: [0.0, 0.0, 1.0],
                origin: [0.0; 3],
            },
            min: [0.0; 3],
            max: [1.0; 3],
        };
        let one = Objects::new(vec![one], 1).unwrap();
        one.write(&mut File::create(&path).unwrap()).unwrap();
        lie(&path, groups, &[]);
        assert!(Objects::read(&path, 1).is_err(), "{groups:?}");
    }
}

#[test]
fn a_window_has_the_rules_of_the_grid() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h");
    let area = Area::new(0.0, 0.0, 10.0, 10.0).unwrap();
    let column = |bad: f32| {
        let values: Vec<f32> = (0..16).map(|i| if i == 1 { bad } else { 0.0 }).collect();
        let field = Field::new("h", DataType::Float32, false);
        let schema = Arc::new(Schema::new(vec![field]));
        RecordBatch::try_new(schema, vec![Arc::new(Float32Array::from(values))]).unwrap()
    };
    for (bad, cols, rows) in [(f32::NAN, "4", "4"), (0.0, "1", "16")] {
        let batch = column(bad);
        let mut file =
            ArrowWriter::try_new(File::create(&path).unwrap(), batch.schema(), None).unwrap();
        for (key, value) in [
            ("arma_terrain_part", "heights 1"),
            ("cols", cols),
            ("rows", rows),
            ("block_cells", "64"),
            ("spacing_m", "8"),
        ] {
            file.append_key_value_metadata(KeyValue::new(key.to_owned(), value.to_owned()));
        }
        file.write(&batch).unwrap();
        file.close().unwrap();
        assert!(Heights::read(&path).is_err(), "{bad} {cols}");
        assert!(Heights::read_area(&path, &area).is_err(), "{bad} {cols}");
    }
}
