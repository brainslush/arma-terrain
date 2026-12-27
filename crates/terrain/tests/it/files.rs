use std::fs;
use std::path::PathBuf;

use arma_terrain::{GameFiles, GamePath, TerrainError};
use proptest::prelude::*;
use tempfile::tempdir;

use arma_terrain_testkit::pbo::{pbo, put};

fn text(files: &GameFiles, path: &str) -> Option<String> {
    let found = files.read(&GamePath::new(path).unwrap()).unwrap()?;
    Some(String::from_utf8(found.bytes).unwrap())
}

#[test]
fn a_game_path_is_lower_case_with_backslashes() {
    let path = GamePath::new("/A3/Map/X.WRP").unwrap();
    assert_eq!(path.as_str(), r"a3\map\x.wrp");
    assert_eq!(GamePath::model(r"\A3\h ").unwrap().as_str(), r"a3\h.p3d");
    assert_eq!(GamePath::model(r"a3\H.P3D").unwrap().as_str(), r"a3\h.p3d");
    for bad in ["", " ", "\\", "a\0b"] {
        assert!(GamePath::new(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_longest_prefix_at_a_folder_border_wins() {
    let dir = tempdir().unwrap();
    put(dir.path(), "a.pbo", "a3", &[(r"map\f", b"short")]);
    put(dir.path(), "b.pbo", r"A3\Map\", &[("F", b"right")]);
    put(dir.path(), "c.pbo", r"a3\ma", &[(r"p\f", b"wrong")]);
    let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
    assert_eq!(text(&files, r"\a3\map\f").as_deref(), Some("right"));
    let found = files
        .read(&GamePath::new(r"a3\map\f").unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(found.pbo, dir.path().join("b.pbo"));
}

#[test]
fn a_file_the_longest_prefix_lacks_comes_from_the_next() {
    let dir = tempdir().unwrap();
    put(dir.path(), "a.pbo", "a3", &[(r"map\only", b"here")]);
    put(dir.path(), "b.pbo", r"a3\map", &[("other", b"x")]);
    let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
    assert_eq!(text(&files, r"a3\map\only").as_deref(), Some("here"));
    assert_eq!(text(&files, r"a3\map\none"), None);
}

#[test]
fn the_folder_listed_later_wins() {
    let dir = tempdir().unwrap();
    let (game, addon) = (dir.path().join("z_game"), dir.path().join("a_mod"));
    put(&game, "x.pbo", "p", &[("f", b"game x"), ("g", b"game x")]);
    put(&game, "sub/y.PBO", "p", &[("g", b"game sub")]);
    put(&addon, "x.pbo", "p", &[("f", b"mod")]);
    let files = GameFiles::open(&[game, addon]).unwrap();
    assert_eq!(text(&files, r"p\f").as_deref(), Some("mod"));
    // Inside one folder the path that sorts later wins.
    assert_eq!(text(&files, r"p\g").as_deref(), Some("game x"));
}

#[test]
fn a_broken_pbo_is_skipped_and_listed() {
    let dir = tempdir().unwrap();
    put(dir.path(), "good.pbo", "p", &[("f", b"good")]);
    fs::write(dir.path().join("bad.pbo"), b"no pbo").unwrap();
    put(dir.path(), "nameless.pbo", "", &[("f", b"x")]);
    let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
    assert_eq!(text(&files, r"p\f").as_deref(), Some("good"));
    let skipped: Vec<PathBuf> = files.skipped().iter().map(|s| s.file.clone()).collect();
    assert_eq!(
        skipped,
        ["bad.pbo", "nameless.pbo"].map(|n| dir.path().join(n))
    );

    let missing = GameFiles::open(&[dir.path().join("none")]);
    assert!(matches!(missing, Err(TerrainError::Io { .. })));
}

#[test]
fn a_file_that_cannot_be_unpacked_is_an_error() {
    // An impossible size, and one the content does not give.
    for unpacked in [u32::MAX, 10] {
        let dir = tempdir().unwrap();
        let mut bytes = pbo("p", &[("f", b"1234")]);
        // The table entry after the name: kind, unpacked size.
        let at = bytes.windows(3).position(|w| w == b"\0f\0").unwrap() + 3;
        bytes[at..at + 4].copy_from_slice(b"srpC");
        bytes[at + 4..at + 8].copy_from_slice(&unpacked.to_le_bytes());
        fs::write(dir.path().join("a.pbo"), bytes).unwrap();
        let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
        let read = files.read(&GamePath::new(r"p\f").unwrap());
        assert!(matches!(read, Err(TerrainError::Unreadable { .. })));
    }
}

#[test]
fn a_folder_may_be_named_like_the_prefix() {
    let dir = tempdir().unwrap();
    put(
        dir.path(),
        "a.pbo",
        "p",
        &[("f", b"outer"), (r"p\f", b"inner")],
    );
    let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
    assert_eq!(text(&files, r"p\f").as_deref(), Some("outer"));
    assert_eq!(text(&files, r"p\p\f").as_deref(), Some("inner"));
}

#[test]
fn threads_can_share_the_files() {
    const fn shared<T: Send + Sync>() {}
    const { shared::<GameFiles>() };
}

#[test]
fn more_pbos_than_may_be_open_at_once() {
    let dir = tempdir().unwrap();
    for i in 0..200 {
        put(
            dir.path(),
            &format!("{i}.pbo"),
            &format!("p{i}"),
            &[("f", b"x")],
        );
    }
    let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
    for i in 0..200 {
        assert!(text(&files, &format!(r"p{i}\f")).is_some());
    }
    #[cfg(target_os = "linux")]
    {
        let open = fs::read_dir("/proc/self/fd").unwrap().flatten();
        let ours = open
            .filter_map(|e| fs::read_link(e.path()).ok())
            .filter(|p| p.starts_with(dir.path()));
        assert!(ours.count() <= 64);
    }
}

proptest! {
    #[test]
    fn random_bytes_never_crash(junk in proptest::collection::vec(any::<u8>(), 0..300), cut in 0_usize..200) {
        let dir = tempdir().unwrap();
        let good = pbo("p", &[("f", b"some text")]);
        fs::write(dir.path().join("a.pbo"), &junk).unwrap();
        let mut mixed = good[..cut.min(good.len())].to_vec();
        mixed.extend(&junk);
        fs::write(dir.path().join("b.pbo"), mixed).unwrap();
        let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
        let _ = files.read(&GamePath::new(r"p\f").unwrap());
    }
}

#[test]
fn the_holder_is_the_pbo_a_file_is_read_from() {
    let [game, mods] = [tempdir().unwrap(), tempdir().unwrap()];
    put(game.path(), "a.pbo", "a3", &[("f", b"old")]);
    put(mods.path(), "b.pbo", "a3", &[("f", b"new")]);
    let files = GameFiles::open(&[game.path().to_owned(), mods.path().to_owned()]).unwrap();
    let all = [game.path().join("a.pbo"), mods.path().join("b.pbo")];
    assert_eq!(files.pbos(), all);
    let path = GamePath::new(r"a3\f").unwrap();
    let holder = files.holder(&path).unwrap();
    assert_eq!(holder, Some(all[1].as_path()));
    assert_eq!(files.read(&path).unwrap().unwrap().pbo, all[1]);
    let none = GamePath::new(r"a3\g").unwrap();
    assert_eq!(files.holder(&none).unwrap(), None);
}
