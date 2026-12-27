//! Opening, extending and copying a map pack.

#![expect(clippy::unwrap_used, reason = "a test fails by panicking")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use arma_terrain_pack::{
    copy, verify, Checksum, Digest, Extender, Gap, GapReason, Inputs, Origin, Pack, PackError,
    PackIndex, PartEntry, PartKey, SourceName, Terrain, TerrainName,
};

const WORLD: &str = "map_testland.pbo";
const HOUSES: &str = "houses.pbo";

fn key(name: &str) -> PartKey {
    PartKey::new(name, 1).unwrap()
}

fn terrain(version: u8) -> Terrain {
    let name = TerrainName::new("testland").unwrap();
    Terrain::new(name, "Testland", Checksum::new([version; 20]), 4096.0).unwrap()
}

fn source(name: &str) -> SourceName {
    SourceName::new(name).unwrap()
}

/// The checksums of the installed files, the houses in version `houses`.
fn installed(houses: u8) -> BTreeMap<SourceName, Checksum> {
    BTreeMap::from([
        (source(WORLD), Checksum::new([1; 20])),
        (source(HOUSES), Checksum::new([houses; 20])),
    ])
}

fn extend(packs: &Path, houses: u8) -> Extender {
    Extender::open(packs, &terrain(1), installed(houses), "test 1").unwrap()
}

fn add(e: &mut Extender, name: &str, sources: &[&str], made_from: &[&str], content: &str) {
    let made_from: Vec<PartKey> = made_from.iter().map(|n| key(n)).collect();
    let sources: Vec<SourceName> = sources.iter().map(|n| source(n)).collect();
    e.add(&key(name), "bin", &origin(&sources, &made_from), |f| {
        f.write_all(content.as_bytes()).unwrap();
        Ok(())
    })
    .unwrap();
}

const fn origin<'a>(sources: &'a [SourceName], made_from: &'a [PartKey]) -> Origin<'a> {
    Origin {
        sources,
        made_from,
        gaps: &[],
        inputs: None,
    }
}

fn read(e: &Extender, name: &str) -> String {
    fs::read_to_string(e.pack().part(&key(name)).unwrap()).unwrap()
}

/// A pack folder where `rocks` is made from `objects`, and that from the houses' models.
fn chain(packs: &Path) {
    let mut e = extend(packs, 1);
    add(&mut e, "models", &[HOUSES], &[], "models 1");
    add(&mut e, "objects", &[WORLD], &["models"], "objects 1");
    add(&mut e, "rocks", &[], &["objects"], "rocks 1");
}

fn age(path: &Path, days: u64) {
    let then = SystemTime::now() - Duration::from_secs(days * 24 * 3600);
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(then).unwrap();
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_partial_pack_is_extended_not_rebuilt() {
    let packs = tempfile::tempdir().unwrap();
    let mut one = extend(packs.path(), 1);
    add(&mut one, "heights", &[WORLD], &[], "heights");
    let path = one.pack().part(&key("heights")).unwrap();
    drop(one);
    age(&path, 3);
    let before = fs::metadata(&path).unwrap().modified().unwrap();

    let mut two = Extender::open(packs.path(), &terrain(1), installed(1), "other 2").unwrap();
    assert!(two.usable(&key("heights")));
    assert!(!two.usable(&key("x.other.grid")));
    add(&mut two, "x.other.grid", &[], &["heights"], "grid");
    drop(two);

    let pack = Pack::open(&terrain(1).folder(packs.path())).unwrap();
    assert_eq!(pack.part(&key("heights")).unwrap(), path);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
    assert!(pack.part(&key("x.other.grid")).is_ok());
    let entry = pack.index().part(&key("heights")).unwrap();
    assert_eq!(entry.tool(), "test 1");
}

#[test]
fn a_part_is_outdated_when() {
    type Change = fn(&Path) -> Extender;
    let cases: [(&str, Change, [bool; 3]); 5] = [
        ("nothing changed", |p| extend(p, 1), [true, true, true]),
        (
            "a source has another checksum, also for what was made from it",
            |p| extend(p, 2),
            [false, false, false],
        ),
        (
            "a source is not installed",
            |p| {
                let mut now = installed(1);
                now.remove(&source(WORLD));
                Extender::open(p, &terrain(1), now, "test 1").unwrap()
            },
            [true, false, false],
        ),
        (
            "a part it was made from was rebuilt",
            |p| {
                let mut e = extend(p, 1);
                add(&mut e, "models", &[HOUSES], &[], "models 2");
                e
            },
            [true, false, false],
        ),
        (
            "its own file has another size, which says nothing about the others",
            |p| {
                let e = extend(p, 1);
                fs::write(e.pack().part(&key("objects")).unwrap(), "short").unwrap();
                e
            },
            [true, false, true],
        ),
    ];
    for (why, change, want) in cases {
        let packs = tempfile::tempdir().unwrap();
        chain(packs.path());
        let e = change(packs.path());
        let got = ["models", "objects", "rocks"].map(|n| e.usable(&key(n)));
        assert_eq!(got, want, "{why}");
        let read = ["models", "objects", "rocks"].map(|n| e.part(&key(n)).is_ok());
        assert_eq!(read, want, "{why}");
    }
}

#[test]
fn a_part_with_gaps_is_usable() {
    let packs = tempfile::tempdir().unwrap();
    let gap = Gap {
        path: r"a3\x.p3d".into(),
        why: GapReason::Missing,
    };
    let inputs = Inputs {
        form: 1,
        sha256: Digest::of(b"looked up"),
        with: BTreeSet::new(),
    };
    let mut e = extend(packs.path(), 1);
    e.add(
        &key("models"),
        "bin",
        &Origin {
            gaps: std::slice::from_ref(&gap),
            inputs: Some(&inputs),
            ..Origin::default()
        },
        |_| Ok(()),
    )
    .unwrap();
    assert!(e.pack().part(&key("models")).is_ok());
    let entry = e.pack().index().part(&key("models")).unwrap();
    assert_eq!(entry.gaps(), [gap]);
    assert_eq!(entry.inputs(), Some(&inputs));
}

#[test]
fn a_damaged_part_can_be_built_again() {
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    let mut e = extend(packs.path(), 1);
    fs::write(e.pack().part(&key("models")).unwrap(), "short").unwrap();
    assert!(!e.usable(&key("models")));
    add(&mut e, "models", &[HOUSES], &[], "models 1");
    assert_eq!(read(&e, "models"), "models 1");
    assert!(e.usable(&key("rocks")));
}

#[test]
fn a_left_out_input_is_no_obstacle() {
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    let from = Pack::open(&terrain(1).folder(packs.path())).unwrap();
    let to = packs.path().join("copy");
    let copied = copy(&from, &to, &[key("rocks")]).unwrap();
    assert!(copied.part(&key("rocks")).is_ok());
    assert_eq!(copied.index().parts().count(), 1);
    assert_eq!(files(&to).len(), 2, "{:?}", files(&to));
    assert_eq!(Pack::open(&to).unwrap().index(), copied.index());

    assert!(matches!(
        copy(&from, &packs.path().join("b"), &[key("heights")]),
        Err(PackError::Missing(_))
    ));
    // Parts of two packs are never mixed.
    assert!(copy(&from, &to, &[key("models")]).is_err());
}

#[test]
fn an_input_or_source_must_be_there_to_make_a_part() {
    let packs = tempfile::tempdir().unwrap();
    let mut e = extend(packs.path(), 1);
    let no_write = |_: &mut File| -> Result<(), PackError> { panic!("nothing to write") };
    let missing = e.add(
        &key("rocks"),
        "bin",
        &origin(&[], &[key("objects")]),
        no_write,
    );
    assert!(matches!(missing, Err(PackError::Missing(k)) if k == key("objects")));
    assert!(e
        .add(
            &key("rocks"),
            "bin",
            &origin(&[source("a.pbo")], &[]),
            no_write
        )
        .is_err());
}

#[test]
fn an_old_terrain_folder_is_not_extended() {
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    fs::rename(
        terrain(1).folder(packs.path()),
        terrain(2).folder(packs.path()),
    )
    .unwrap();
    let opened = Extender::open(packs.path(), &terrain(2), installed(1), "test 1");
    assert!(matches!(opened, Err(PackError::OtherTerrain { .. })));
}

#[test]
fn a_failed_write_leaves_the_pack_as_it_was() {
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    let folder = terrain(1).folder(packs.path());
    let before = (files(&folder), fs::read(folder.join("index.json")).unwrap());
    let mut e = extend(packs.path(), 1);
    let failed = e.add(
        &key("models"),
        "bin",
        &origin(&[source(HOUSES)], &[]),
        |f| {
            f.write_all(b"half").unwrap();
            Err(PackError::Missing(key("models")))
        },
    );
    assert!(failed.is_err());
    let after = (files(&folder), fs::read(folder.join("index.json")).unwrap());
    assert_eq!(after, before);
    assert_eq!(read(&e, "models"), "models 1");
}

#[test]
fn a_rebuilt_part_never_touches_the_old_file() {
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    let mut e = extend(packs.path(), 1);
    let old: PathBuf = e.pack().part(&key("models")).unwrap();
    // Written long ago, replaced now: a reader may be about to open it.
    age(&old, 3);
    add(&mut e, "models", &[HOUSES], &[], "models 2");
    assert_eq!(fs::read_to_string(old).unwrap(), "models 1");
    assert_eq!(read(&e, "models"), "models 2");
}

#[test]
fn cleanup_deletes_only_own_old_leftovers() {
    let packs = tempfile::tempdir().unwrap();
    let mut e = extend(packs.path(), 1);
    add(&mut e, "heights", &[WORLD], &[], "heights");
    let listed = e.pack().part(&key("heights")).unwrap();
    let folder = terrain(1).folder(packs.path());
    let put = |name: &str, days: u64| {
        fs::write(folder.join(name), "x").unwrap();
        age(&folder.join(name), days);
    };
    put("heights.0123456789ab.parquet", 2);
    put("heights.1123456789ab.parquet", 0);
    put("x.other.grid.0123456789ab.bin", 2);
    put("x.test.own.0123456789ab.bin", 2);
    put("notes.txt", 2);
    put(".objects.tmp", 0);
    put(".x.other.grid.tmp", 2);
    age(&listed, 2);
    add(&mut e, "x.test.own", &[], &[], "own");
    let own = e.pack().part(&key("x.test.own")).unwrap();
    let name = |p: &Path| p.file_name().unwrap().to_str().unwrap().to_owned();
    let mut want = vec![
        ".lock".to_owned(),
        ".x.other.grid.tmp".to_owned(),
        "heights.1123456789ab.parquet".to_owned(),
        name(&listed),
        "index.json".to_owned(),
        "notes.txt".to_owned(),
        "x.other.grid.0123456789ab.bin".to_owned(),
        name(&own),
    ];
    want.sort();
    assert_eq!(files(&folder), want);
}

#[test]
fn a_second_writer_waits() {
    let packs = tempfile::tempdir().unwrap();
    let mut first = extend(packs.path(), 1);
    let (tell, told) = mpsc::channel();
    let path = packs.path().to_owned();
    let second = std::thread::spawn(move || {
        let e = extend(&path, 1);
        tell.send(e.usable(&key("heights"))).unwrap();
    });
    assert!(told.recv_timeout(Duration::from_millis(300)).is_err());
    add(&mut first, "heights", &[WORLD], &[], "heights");
    drop(first);
    let sees_the_first_ones_part = told.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(sees_the_first_ones_part);
    second.join().unwrap();
}

#[test]
fn verify_finds_a_changed_byte() {
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    let pack = Pack::open(&terrain(1).folder(packs.path())).unwrap();
    verify(&pack).unwrap();
    fs::write(pack.part(&key("objects")).unwrap(), "objects 2").unwrap();
    assert!(pack.part(&key("objects")).is_ok(), "the size is the same");
    assert!(matches!(verify(&pack), Err(PackError::Invalid { .. })));

    // The size counts too: a part of another size is not usable.
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    let path = terrain(1).folder(packs.path()).join("index.json");
    let mut index: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    index["parts"][0]["bytes"] = 1.into();
    fs::write(&path, index.to_string()).unwrap();
    let pack = Pack::open(path.parent().unwrap()).unwrap();
    assert!(matches!(verify(&pack), Err(PackError::Invalid { .. })));
}

#[test]
fn parts_made_from_each_other_do_not_hang() {
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    let folder = terrain(1).folder(packs.path());
    let path = folder.join("index.json");
    let mut index: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let rocks = serde_json::json!([{
        "name": "rocks", "version": 1, "sha256": index["parts"][2]["sha256"]
    }]);
    assert_eq!(index["parts"][0]["name"], "models");
    index["parts"][0]["made_from"] = rocks;
    fs::write(&path, index.to_string()).unwrap();
    let pack = Pack::open(&folder).unwrap();
    assert!(pack.part(&key("rocks")).is_ok());
}

#[test]
fn what_a_later_version_wrote_into_the_index_stays() {
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    let path = terrain(1).folder(packs.path()).join("index.json");
    let json =
        || -> serde_json::Value { serde_json::from_slice(&fs::read(&path).unwrap()).unwrap() };
    let mut index = json();
    index["later"] = "pack".into();
    index["parts"][0]["later"] = serde_json::json!({"of": "part"});
    fs::write(&path, index.to_string()).unwrap();
    add(&mut extend(packs.path(), 1), "x.test.own", &[], &[], "own");
    assert_eq!(json()["later"], index["later"]);
    assert_eq!(json()["parts"][0], index["parts"][0]);

    let from = Pack::open(path.parent().unwrap()).unwrap();
    let to = packs.path().join("copy");
    copy(&from, &to, &[key("models")]).unwrap();
    let copied = fs::read(to.join("index.json")).unwrap();
    let copied: serde_json::Value = serde_json::from_slice(&copied).unwrap();
    assert_eq!(copied["later"], index["later"]);
}

#[test]
fn a_broken_off_copy_can_be_repeated() {
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    let from = Pack::open(&terrain(1).folder(packs.path())).unwrap();
    let to = packs.path().join("copy");
    fs::create_dir(&to).unwrap();
    let models = from.part(&key("models")).unwrap();
    fs::write(to.join(models.file_name().unwrap()), "half").unwrap();
    let copied = copy(&from, &to, &[key("models")]).unwrap();
    verify(&copied).unwrap();

    let other = packs.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("notes.txt"), "mine").unwrap();
    assert!(copy(&from, &other, &[key("models")]).is_err());
}

#[test]
fn a_part_is_never_made_from_itself() {
    let packs = tempfile::tempdir().unwrap();
    chain(packs.path());
    let mut e = extend(packs.path(), 1);
    for input in ["models", "rocks"] {
        let added = e.add(&key("models"), "bin", &origin(&[], &[key(input)]), |_| {
            Ok(())
        });
        assert!(matches!(added, Err(PackError::Invalid { .. })), "{input}");
    }
}

#[test]
fn a_long_chain_of_parts_is_no_problem() {
    let dir = tempfile::tempdir().unwrap();
    let digest = Digest::new([0; 32]);
    let mut index = PackIndex::new(terrain(1));
    let name = |i: u32| key(&format!("p{i}"));
    for i in 0..20_000 {
        let made_from = vec![(name(i + 1), digest)];
        let entry = PartEntry::new(
            name(i),
            "bin",
            digest,
            0,
            "test 1",
            BTreeMap::new(),
            made_from,
        );
        index.insert(entry.unwrap());
    }
    fs::write(dir.path().join("index.json"), index.to_bytes()).unwrap();
    fs::write(dir.path().join(index.part(&name(0)).unwrap().file()), "").unwrap();
    assert!(Pack::open(dir.path()).unwrap().part(&name(0)).is_ok());
}
