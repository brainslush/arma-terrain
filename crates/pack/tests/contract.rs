//! `docs/mappack.md` says what the files hold.

#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]

use std::collections::BTreeMap;
use std::fs::File;
use std::path::Path;

use arma_terrain_pack::{
    write_icons, write_models, write_solids, Building, FlatPart, Forest, Heights, Objects, Place,
    Road, Rock, RockArea, SharedPart, Wall, Water,
};
use arrow_schema::DataType;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

/// A part as version and columns, each a name and a type.
type Part = (String, Vec<(String, String)>);

fn type_name(kind: &DataType) -> String {
    match kind {
        DataType::UInt32 => "uint32".into(),
        DataType::Float32 => "float32".into(),
        DataType::Boolean => "bool".into(),
        DataType::Utf8 => "text".into(),
        DataType::Binary => "bytes".into(),
        DataType::List(item) => format!("list of {}", type_name(item.data_type())),
        DataType::Struct(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .map(|f| format!("{} {}", f.name(), type_name(f.data_type())))
                .collect();
            format!("struct of {}", fields.join(", "))
        }
        other => panic!("a type the document has no word for: {other}"),
    }
}

/// The part a file says it holds, with its columns.
fn part_in(path: &Path) -> (String, Part) {
    let file = ParquetRecordBatchReaderBuilder::try_new(File::open(path).unwrap()).unwrap();
    let pairs = file.metadata().file_metadata().key_value_metadata();
    let label = pairs.unwrap().iter().find(|p| p.key == "arma_terrain_part");
    let label = label.unwrap().value.clone().unwrap();
    let (name, version) = label.split_once(' ').unwrap();
    let columns = file.schema().fields().iter().map(|f| {
        assert!(!f.is_nullable(), "{label}: {} may be empty", f.name());
        (f.name().clone(), type_name(f.data_type()))
    });
    (name.to_owned(), (version.to_owned(), columns.collect()))
}

fn written_parts() -> BTreeMap<String, Part> {
    let writers: [fn(&mut File); 13] = [
        |f| {
            Heights::new(2, 2, 1.0, vec![0.0; 4])
                .unwrap()
                .write(f)
                .unwrap();
        },
        |f| write_models(&[], f).unwrap(),
        |f| write_solids(&[], f).unwrap(),
        |f| Objects::new(Vec::new(), 0).unwrap().write(f).unwrap(),
        |f| Building::write(&[], f).unwrap(),
        |f| Road::write(&[], f).unwrap(),
        |f| Forest::write(&[], f).unwrap(),
        |f| Water::write(&[], f).unwrap(),
        |f| Place::write(&[], f).unwrap(),
        |f| Wall::write(&[], f).unwrap(),
        |f| Rock::write(&[], f).unwrap(),
        |f| RockArea::write(&[], f).unwrap(),
        |f| write_icons(&[], f).unwrap(),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("part");
    writers
        .iter()
        .map(|write| {
            write(&mut File::create(&path).unwrap());
            part_in(&path)
        })
        .collect()
}

/// The parts of the document: each `### ` section under `## Parts` with its version and table.
fn documented_parts(document: &str) -> BTreeMap<String, Part> {
    let parts = document.split("\n## Parts\n").nth(1).unwrap();
    let parts = parts.split("\n## ").next().unwrap();
    let mut out = BTreeMap::new();
    for section in parts.split("\n### ").skip(1) {
        let name = section.lines().next().unwrap().trim_matches('`');
        let version = section.lines().find_map(|l| l.strip_prefix("Version: "));
        let rows = section.lines().filter(|l| l.starts_with("| `"));
        let columns = rows.map(|row| {
            let mut cells = row
                .split('|')
                .map(|c| c.trim().trim_matches('`').to_owned());
            (cells.nth(1).unwrap(), cells.next().unwrap())
        });
        out.insert(
            name.to_owned(),
            (version.unwrap_or("none").to_owned(), columns.collect()),
        );
    }
    out
}

#[test]
fn the_document_lists_every_part_and_column() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/mappack.md");
    let document = std::fs::read_to_string(path).unwrap();
    let written = written_parts();
    assert_eq!(documented_parts(&document), written);

    let mut keys: Vec<String> = SharedPart::ALL
        .iter()
        .map(|p| p.key().to_string())
        .collect();
    keys.sort();
    let named = written
        .iter()
        .map(|(name, (version, _))| format!("{name} version {version}"));
    assert_eq!(keys, named.collect::<Vec<_>>());
}
