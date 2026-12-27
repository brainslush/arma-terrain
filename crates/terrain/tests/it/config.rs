use std::collections::BTreeSet;
use std::path::Path;

use arma_terrain::{GameConfig, GameFiles, Value};
use proptest::prelude::*;
use tempfile::tempdir;

use arma_terrain_testkit::pbo::put;
use arma_terrain_testkit::rap::Rap::{Append, Class, Delete, Extern, Set};
use arma_terrain_testkit::rap::Val::{A, F, I, T};
use arma_terrain_testkit::rap::{rap, Rap};

/// The config of an install with one PBO per list of entries.
fn config(addons: &[Vec<Rap>]) -> GameConfig {
    let dir = tempdir().unwrap();
    for (i, entries) in addons.iter().enumerate() {
        add(dir.path(), i, &[("config.bin", &rap(entries))]);
    }
    read(dir.path())
}

fn add(dir: &Path, i: usize, files: &[(&str, &[u8])]) {
    put(dir, &format!("{i}.pbo"), &format!("addon{i}"), files);
}

fn read(dir: &Path) -> GameConfig {
    GameConfig::read(&GameFiles::open(&[dir.to_owned()]).unwrap()).unwrap()
}

fn patch(name: &'static str, needs: &'static str) -> Rap {
    let needs = Set("requiredAddons", A(vec![T(needs), T("unknown")]));
    Class("CfgPatches", "", vec![Class(name, "", vec![needs])])
}

#[test]
fn addons_merge_in_the_order_they_require() {
    let config = config(&[
        vec![patch("B", "a"), Class("X", "", vec![Set("v", T("from b"))])],
        vec![
            patch("A", "c"),
            Class("X", "", vec![Set("v", T("from a")), Set("w", F(1.0))]),
        ],
        vec![patch("C", "none"), Class("X", "", vec![Set("w", F(2.0))])],
    ]);
    let x = config.class(&["x"]).unwrap();
    assert_eq!(x.text("v"), Some("from b"));
    assert_eq!(x.number("w"), Some(1.0));
    assert_eq!(config.sources().len(), 3);
}

#[test]
fn the_games_base_config_merges_first() {
    let dir = tempdir().unwrap();
    let icon = |v| rap(&[Class("X", "", vec![Set("icon", T(v))])]);
    add(dir.path(), 0, &[("config.bin", &icon("addon"))]);
    // It names no addon, and its folder may be listed last.
    let base = icon("base");
    put(dir.path(), "z.pbo", "bin", &[("config.bin", &base)]);
    let config = read(dir.path());
    assert_eq!(config.class(&["X"]).unwrap().text("icon"), Some("addon"));
}

#[test]
fn the_config_of_a_replaced_pbo_does_not_count() {
    let [game, mods] = [tempdir().unwrap(), tempdir().unwrap()];
    let base = |key, v| {
        let x = Class("X", "", vec![Set(key, T(v)), Set("v", T(v))]);
        rap(&[patch("base", "none"), x])
    };
    let user = rap(&[patch("user", "base")]);
    put(game.path(), "a_user.pbo", "user", &[("config.bin", &user)]);
    put(
        game.path(),
        "base.pbo",
        "base",
        &[("config.bin", &base("old", "game"))],
    );
    put(
        mods.path(),
        "base.pbo",
        "base",
        &[("config.bin", &base("new", "mod"))],
    );
    let folders = [game.path().to_owned(), mods.path().to_owned()];
    let config = GameConfig::read(&GameFiles::open(&folders).unwrap()).unwrap();
    let x = config.class(&["X"]).unwrap();
    assert_eq!((x.text("v"), x.text("old")), (Some("mod"), None));
    assert_eq!(config.sources().len(), 2);
}

#[test]
fn a_class_sees_inherited_values_and_classes() {
    let config = config(&[vec![
        Class(
            "Base",
            "",
            vec![
                Set("size", F(1.5)),
                Class("Zed", "", vec![Set("v", I(1))]),
                Class("Alpha", "", vec![Set("v", I(2))]),
            ],
        ),
        Class(
            "Child",
            "Base",
            vec![
                Class("New", "", vec![]),
                // Inherits from the outer Alpha, not from itself.
                Class("Alpha", "Alpha", vec![Set("w", I(3))]),
            ],
        ),
        Extern("Elsewhere"),
    ]]);
    let child = config.class(&["CHILD"]).unwrap();
    assert_eq!(child.number("SIZE"), Some(1.5));
    let names: Vec<_> = child
        .classes()
        .iter()
        .map(|c| c.name().to_owned())
        .collect();
    assert_eq!(names, ["New", "Alpha", "Zed"]);
    let alpha = child.class("alpha").unwrap();
    assert_eq!(
        (alpha.number("v"), alpha.number("w")),
        (Some(2.0), Some(3.0))
    );
    assert!(child.is_kind_of("base") && child.is_kind_of("child") && !child.is_kind_of("zed"));
    assert!(config.class(&["elsewhere"]).is_some());
    assert!(config.class(&["Child", "none"]).is_none());
}

#[test]
fn plus_equals_appends_and_delete_removes() {
    let config = config(&[
        vec![
            patch("a", "none"),
            Class(
                "X",
                "",
                vec![Set("list", A(vec![T("one")])), Class("Gone", "", vec![])],
            ),
        ],
        vec![
            patch("b", "a"),
            Class(
                "X",
                "",
                vec![Append("list", vec![T("two")]), Delete("Gone")],
            ),
        ],
    ]);
    let x = config.class(&["X"]).unwrap();
    let list = [Value::Text("one".into()), Value::Text("two".into())];
    assert_eq!(x.array("list"), list);
    assert!(x.class("Gone").is_none() && x.classes().is_empty());
}

#[test]
fn plus_equals_adds_to_an_inherited_list() {
    let list = |v| vec![T(v)];
    let config = config(&[vec![
        Class("A", "", vec![Set("list", A(list("a")))]),
        Class("B", "A", vec![Append("list", list("b"))]),
        Class("C", "B", vec![Append("list", list("c"))]),
    ]]);
    let c = config.class(&["C"]).unwrap();
    let texts: Vec<_> = c.array("list").iter().filter_map(Value::text).collect();
    assert_eq!(texts, ["a", "b", "c"]);
}

#[test]
fn numbers_may_be_written_as_sums() {
    let cases = [
        ("0.9 * 16 * 0.05", Some(0.9 * 16.0 * 0.05)),
        ("(1 + 2) / 4", Some(0.75)),
        ("-2 - 1", Some(-3.0)),
        ("safezoneX + 1", None),
        ("1 / 0", None),
        ("", None),
    ];
    for (text, wanted) in cases {
        let config = config(&[vec![Class("X", "", vec![Set("n", T(text))])]]);
        assert_eq!(config.class(&["X"]).unwrap().number("n"), wanted, "{text}");
    }
    let config = config(&[vec![Class("X", "", vec![Set("n", I(100_000))])]]);
    assert_eq!(config.class(&["X"]).unwrap().number("n"), Some(100_000.0));
}

#[test]
fn text_keys_are_translated() {
    let dir = tempdir().unwrap();
    let table =
        br#"<Project><Key ID="STR_Both"><Original>Orig</Original><English>A &amp; B</English></Key>
        <Key ID="str_one"><Original>Only</Original></Key></Project>"#;
    let entries = [Class(
        "X",
        "",
        vec![
            Set("both", T("$STR_BOTH")),
            Set("one", T("$str_One")),
            Set("none", T("$STR_none")),
            Set("plain", T("Plain")),
        ],
    )];
    add(
        dir.path(),
        0,
        &[
            ("config.bin", &rap(&entries)),
            (r"lang\stringtable.xml", table),
        ],
    );
    let config = read(dir.path());
    let x = config.class(&["X"]).unwrap();
    let texts = ["both", "one", "none", "plain"].map(|k| x.text(k).unwrap());
    assert_eq!(texts, ["A & B", "Only", "$STR_none", "Plain"]);
}

#[test]
fn nested_classes_with_unknown_bases_are_looked_up_at_once() {
    let mut nested = Class("N", "unknown", vec![]);
    for _ in 0..50 {
        nested = Class("N", "unknown", vec![nested]);
    }
    let config = config(&[vec![nested]]);
    let innermost = config.class(&["N"; 51]).unwrap();
    assert_eq!(innermost.number("v"), None);
}

#[test]
fn circles_and_deep_nesting_end() {
    let circle = config(&[vec![
        Class("A", "B", vec![Set("v", I(1))]),
        Class("B", "A", vec![]),
    ]]);
    let b = circle.class(&["B"]).unwrap();
    assert_eq!((b.number("v"), b.number("w")), (Some(1.0), None));
    assert!(b.classes().is_empty());

    let mut nested = Class("N", "", vec![]);
    for _ in 0..200 {
        nested = Class("N", "", vec![nested]);
    }
    let deep = config(&[vec![nested], vec![Class("Good", "", vec![])]]);
    assert_eq!(deep.skipped().len(), 1);
    assert!(deep.class(&["N"]).is_none() && deep.class(&["Good"]).is_some());

    // Two classes whose bodies are the root itself: 2^n bodies for n levels.
    let mut twice = rap(&[Class("A", "", vec![]), Class("B", "", vec![])]);
    for name in [b"A\0", b"B\0"] {
        let at = twice.windows(2).position(|w| w == name).unwrap() + 2;
        twice[at..at + 4].copy_from_slice(&16_u32.to_le_bytes());
    }
    let dir = tempdir().unwrap();
    add(dir.path(), 0, &[("config.bin", &twice)]);
    assert_eq!(read(dir.path()).skipped().len(), 1);
}

#[test]
fn classes_that_share_a_long_body_are_damage() {
    let long = "x".repeat(10_000).leak();
    let mut entries = vec![Class("Long", "", vec![Set("t", T(long))])];
    entries.extend((0..100).map(|_| Class("Short", "", vec![])));
    let mut bytes = rap(&entries);
    let body = |name: &[u8], bytes: &[u8]| {
        bytes.windows(name.len()).position(|w| w == name).unwrap() + name.len()
    };
    let at = body(b"Long\0", &bytes);
    let long_body: [u8; 4] = bytes[at..at + 4].try_into().unwrap();
    let mut from = 0;
    for _ in 0..100 {
        let at = from + body(b"Short\0", &bytes[from..]);
        bytes[at..at + 4].copy_from_slice(&long_body);
        from = at;
    }
    let dir = tempdir().unwrap();
    add(dir.path(), 0, &[("config.bin", &bytes)]);
    assert_eq!(read(dir.path()).skipped().len(), 1);
}

proptest! {
    #[test]
    fn random_configs_never_crash(junk in proptest::collection::vec(any::<u8>(), 0..200)) {
        let mut bytes = b"\0raP".to_vec();
        bytes.extend([0; 12]);
        bytes.extend(junk);
        let dir = tempdir().unwrap();
        add(dir.path(), 0, &[("config.bin", &bytes), ("stringtable.xml", &bytes)]);
        let _ = read(dir.path()).class(&["a"]);
    }
}

#[test]
fn a_value_knows_the_pbo_that_gives_it() {
    let dir = tempdir().unwrap();
    let addon = |i, entries: &[Rap]| add(dir.path(), i, &[("config.bin", &rap(entries))]);
    let base = vec![
        Set("speed", F(1.0)),
        Set("name", T("$STR_x")),
        Set("list", A(vec![F(1.0)])),
    ];
    addon(0, &[Class("Base", "", base)]);
    addon(1, &[Class("Child", "Base", vec![Set("size", F(1.0))])]);
    let changes = vec![Set("size", F(2.0)), Append("list", vec![F(2.0)])];
    addon(2, &[Class("Child", "Base", changes)]);
    let texts = r#"<Key ID="STR_X"><English>text</English></Key>"#;
    add(dir.path(), 3, &[("stringtable.xml", texts.as_bytes())]);
    let config = read(dir.path());
    let child = config.class(&["Child"]).unwrap();
    let table: [(&[&str], &[&str]); 5] = [
        (&["Speed"], &["0"]),
        (&["size"], &["2"]),
        (&["name"], &["0", "3"]),
        (&["list"], &["2"]),
        (&["none", "size", "speed"], &["0", "2"]),
    ];
    for (keys, want) in table {
        let found = child.sources(keys).into_iter();
        let names: Vec<_> = found.map(|p| p.file_stem().unwrap()).collect();
        assert_eq!(names, want, "{keys:?}");
    }
}

#[test]
fn a_class_knows_the_pbos_that_define_and_delete() {
    let dir = tempdir().unwrap();
    let addon = |i, entries: &[Rap]| add(dir.path(), i, &[("config.bin", &rap(entries))]);
    let base = Class("Base", "", vec![Class("In", "", vec![])]);
    addon(0, &[base, Class("Old", "", vec![])]);
    addon(1, &[Class("Child", "Base", vec![])]);
    // It changes a value, but not what the class is.
    addon(2, &[Class("Child", "Base", vec![Set("speed", F(1.0))])]);
    addon(
        3,
        &[Class("Base", "Old", vec![Delete("In"), Delete("None")])],
    );
    let config = read(dir.path());
    let child = config.class(&["Child"]).unwrap();
    let names = |pbos: BTreeSet<&Path>| -> Vec<String> {
        let names = pbos.into_iter().map(|p| p.file_stem().unwrap());
        names.map(|n| n.to_str().unwrap().to_owned()).collect()
    };
    assert_eq!(names(child.makers()), ["0", "1", "3"]);
    assert_eq!(names(child.removers()), ["3"]);
}
