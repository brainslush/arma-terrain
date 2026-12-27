//! The identifiers and the index of a map pack.

#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]

use std::collections::{BTreeMap, BTreeSet};

use arma_terrain_pack::{
    pbo_checksum, Checksum, Digest, Gap, GapReason, Inputs, PackError, PackIndex, PartEntry,
    PartKey, SourceName, Terrain, TerrainName,
};
use proptest::prelude::*;

fn checksum(b: u8) -> Checksum {
    Checksum::new([b; 20])
}

fn key(name: &str, version: u32) -> PartKey {
    PartKey::new(name, version).unwrap()
}

fn gap(path: &str, why: GapReason) -> Gap {
    Gap {
        path: path.to_owned(),
        why,
    }
}

fn terrain() -> Terrain {
    Terrain::new(
        TerrainName::new("Testland").unwrap(),
        "Test Land",
        checksum(7),
        8192.0,
    )
    .unwrap()
}

fn entry(name: &str, version: u32, digest: u8) -> PartEntry {
    PartEntry::new(
        key(name, version),
        "parquet",
        Digest::new([digest; 32]),
        10,
        "test 1",
        BTreeMap::new(),
        Vec::new(),
    )
    .unwrap()
}

/// The JSON of a valid index with one part ("rocks" 1).
fn json() -> serde_json::Value {
    let mut index = PackIndex::new(terrain());
    index.insert(entry("rocks", 1, 0xab));
    serde_json::from_slice(&index.to_bytes()).unwrap()
}

#[test]
fn a_pbo_is_known_by_its_trailer() {
    let sha1 = |b: &[u8]| {
        use sha1::Digest as _;
        Checksum::new(sha1::Sha1::digest(b).into())
    };
    let trailer = [&b"content"[..], &[0], &[9; 20]].concat();
    let no_zero = [&b"content"[..], &[1], &[9; 20]].concat();
    let cases: [(&[u8], Checksum); 4] = [
        (&trailer, checksum(9)),
        (&no_zero, sha1(&no_zero)),
        (&[0; 20], sha1(&[0; 20])),
        (&[], sha1(&[])),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pbo");
    for (bytes, want) in cases {
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(pbo_checksum(&path).unwrap(), want, "{} bytes", bytes.len());
    }
}

#[test]
fn names_that_leave_the_folder_are_refused() {
    for name in [
        "", "../a", "a/b", "a\\b", "c:a", "a.b", "x", "x.", "x.a", "x.a.", "x..b", "x.a.b.c", "A",
        "é", "con", "lpt1", "index",
    ] {
        assert!(PartKey::new(name, 1).is_err(), "part {name:?}");
    }
    for name in ["", "..", "a/b", "a.b", "NUL", "com1", &"a".repeat(65)] {
        assert!(TerrainName::new(name).is_err(), "terrain {name:?}");
    }
    assert!(PartKey::new("model_solids", 1).is_ok());
    assert!(PartKey::new("x.tool.grid_2", 1).unwrap().is_foreign());

    let file = "rocks.abababababab.parquet";
    assert_eq!(json()["parts"][0]["file"], file);
    for bad in [
        "../rocks.abababababab.parquet",
        "/etc/rocks.abababababab.parquet",
        "heights.abababababab.parquet",
        "rocks.cdcdcdcdcdcd.parquet",
        "rocks.abababababab.",
        "rocks.abababababab.par/quet",
        "rocks.abababababab",
    ] {
        let mut index = json();
        index["parts"][0]["file"] = bad.into();
        let parsed = PackIndex::parse(index.to_string().as_bytes());
        assert!(matches!(parsed, Err(PackError::Invalid { .. })), "{bad}");
    }
}

#[test]
fn a_source_is_the_same_file_for_every_tool() {
    let name = SourceName::new("Map_Testland.pbo").unwrap();
    assert_eq!(name, SourceName::new("map_testland.PBO").unwrap());
    for with_folder in ["addons/a.pbo", "addons\\a.pbo", ""] {
        assert!(SourceName::new(with_folder).is_err(), "{with_folder:?}");
    }
}

#[test]
fn a_newer_pack_format_is_refused() {
    let mut index = json();
    index["format"] = 1.into();
    // Whatever else a newer format changed is not looked at.
    index["parts"] = "elsewhere".into();
    let parsed = PackIndex::parse(index.to_string().as_bytes());
    assert!(matches!(parsed, Err(PackError::UnknownFormat(1))));
}

#[test]
fn gaps_and_inputs_are_kept_in_the_index() {
    let missing = gap(r"a3\b.p3d", GapReason::Missing);
    let unreadable = gap(r"a3\a.p3d", GapReason::Unreadable);
    let given = vec![missing.clone(), unreadable.clone(), missing.clone()];
    let mut index = PackIndex::new(terrain());
    let inputs = Inputs {
        form: 7,
        sha256: Digest::of(b"looked up"),
        with: BTreeSet::from([SourceName::new("mod.pbo").unwrap()]),
    };
    index.insert(entry("models", 1, 1).with_gaps(given).with_inputs(inputs));
    let read = PackIndex::parse(&index.to_bytes()).unwrap();
    assert_eq!(read, index);
    let held = read.part(&key("models", 1)).unwrap();
    assert_eq!(held.gaps(), [unreadable, missing]);

    for field in ["gaps", "inputs"] {
        assert!(json()["parts"][0].get(field).is_none());
    }
    let mut other = json();
    other["parts"][0]["gaps"] = serde_json::json!([{"path": "x", "why": "lost"}]);
    let refused = PackIndex::parse(&serde_json::to_vec(&other).unwrap());
    assert!(matches!(refused, Err(PackError::Invalid { .. })));
}

#[test]
fn one_part_can_stand_in_two_versions() {
    let mut index = PackIndex::new(terrain());
    index.insert(entry("rocks", 1, 1));
    index.insert(entry("rocks", 2, 2));
    let back = PackIndex::parse(&index.to_bytes()).unwrap();
    assert_eq!(back.part(&key("rocks", 1)), Some(&entry("rocks", 1, 1)));
    assert_eq!(back.part(&key("rocks", 2)), Some(&entry("rocks", 2, 2)));

    let mut twice = json();
    let again = twice["parts"][0].clone();
    twice["parts"].as_array_mut().unwrap().push(again);
    let parsed = PackIndex::parse(twice.to_string().as_bytes());
    assert!(matches!(parsed, Err(PackError::Invalid { .. })));
}

fn any_entry() -> impl Strategy<Value = PartEntry> {
    (
        // No name that Windows reserves, such as "aux", and not "index".
        "(x\\.[a-z]{1,2}\\.)?p_[a-z_]{2,7}",
        0_u32..5,
        "[a-z0-9]{1,8}",
        any::<([u8; 32], u64)>(),
        ".{0,12}",
        prop::collection::btree_map(
            "[^/\\\\]{1,12}".prop_map(|n| SourceName::new(&n).unwrap()),
            any::<[u8; 20]>().prop_map(Checksum::new),
            0..4,
        ),
        prop::collection::vec(("p_[a-z]{2,6}", 0_u32..5, any::<[u8; 32]>()), 0..3),
    )
        .prop_map(|(name, version, ext, (sha, bytes), tool, sources, made)| {
            let made = made
                .into_iter()
                .map(|(n, v, d)| (key(&n, v), Digest::new(d)))
                .collect();
            PartEntry::new(
                key(&name, version),
                &ext,
                Digest::new(sha),
                bytes,
                &tool,
                sources,
                made,
            )
            .unwrap()
        })
}

proptest! {
    #[test]
    fn an_index_reads_back_as_written(
        parts in prop::collection::vec(any_entry(), 0..6),
        size in 1.0_f32..100_000.0,
        display in ".{0,20}",
    ) {
        let name = TerrainName::new("altis_2").unwrap();
        let mut index = PackIndex::new(Terrain::new(name, &display, checksum(1), size).unwrap());
        for p in parts {
            index.insert(p);
        }
        prop_assert_eq!(PackIndex::parse(&index.to_bytes()).unwrap(), index);
    }

    #[test]
    fn no_bytes_make_the_index_parser_panic(cut in 0_usize..2000, flip in 0_usize..2000, to: u8) {
        let mut bytes = json().to_string().into_bytes();
        let at = flip % bytes.len();
        bytes[at] = to;
        bytes.truncate(cut);
        let _ = PackIndex::parse(&bytes);
    }
}
