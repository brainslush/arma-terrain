use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use arma_terrain_bake::{BakeError, PARTS};
use arma_terrain_pack::{
    Digest, Extender, GapReason, Origin, Pack, PartKey, SharedPart, SourceName,
};
use arma_terrain_testkit::oprw::Oprw;
use arma_terrain_testkit::rap::Rap::{Class, Delete, Set};
use arma_terrain_testkit::rap::Val::{A, F, T};
use arma_terrain_testkit::rap::{rap, Rap};
use arma_terrain_testkit::shape::shp;

use crate::common::{at, gap, Install};
use crate::icons::PAA;
use crate::shelf::{model, Box3, Scene};

const BOX: Box3 = ([0.0; 3], [2.0; 3]);
const GAME: [&str; 1] = ["game"];
const WITH_MOD: [&str; 2] = ["game", "mod"];

/// What is made from the models.
const FROM_MODELS: [SharedPart; 8] = [
    SharedPart::Models,
    SharedPart::ModelSolids,
    SharedPart::Objects,
    SharedPart::Buildings,
    SharedPart::Places,
    SharedPart::Walls,
    SharedPart::Rocks,
    SharedPart::RockAreas,
];
const OTHERS: [SharedPart; 5] = [
    SharedPart::Heights,
    SharedPart::Roads,
    SharedPart::Forest,
    SharedPart::Water,
    SharedPart::Icons,
];

/// A world with the models a and b, both in the game.
fn scene() -> Scene {
    let place = at([10.0, 10.0, 0.0]);
    let world = Oprw {
        objects: vec![(1, 0, place), (2, 1, place)],
        ..Oprw::default()
    };
    let house = |name| (name, model(BOX, &[("map", "house")], &[BOX]));
    Scene::new(world, vec![house("a.p3d"), house("b.p3d")])
}

fn bake(scene: &Scene, folders: &[&str]) -> Vec<SharedPart> {
    let report = scene.install.bake_from(folders, &scene.shelf, &PARTS);
    report.unwrap().built
}

/// Puts a config of these entries into the folder `mod`.
fn add_config(scene: &Scene, entries: &[Rap]) {
    let files: [(&str, &[u8]); 1] = [("config.bin", &rap(entries))];
    scene.install.put("mod/mod_c.pbo", "mod_c", &files);
}

/// Every file of a folder with its content.
fn content(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let files = fs::read_dir(folder).unwrap().map(|file| {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        (name, fs::read(path).unwrap())
    });
    files.collect()
}

#[test]
fn a_second_bake_builds_nothing() {
    let scene = scene();
    let first = scene.bake(&PARTS);
    assert_eq!((&first.built[..], &first.kept[..]), (&PARTS[..], &[][..]));
    let before = content(&first.folder);
    scene.shelf.reads.set(0);
    let second = scene.bake(&PARTS);
    assert_eq!((&second.built[..], &second.kept[..]), (&[][..], &PARTS[..]));
    assert_eq!(content(&first.folder), before);
    assert_eq!(scene.shelf.reads.get(), 0);
    assert!(second.no_forest_grid);
}

#[test]
fn a_pack_without_rocks_gets_them_and_keeps_the_rest() {
    let both = [SharedPart::Rocks, SharedPart::RockAreas];
    for missing in [&both[..], &both[1..]] {
        let scene = scene();
        let rest = &PARTS[..PARTS.len() - missing.len()];
        scene.bake(rest);
        let report = scene.bake(&PARTS);
        assert_eq!(report.built, missing);
        assert_eq!(report.kept, rest);
    }
}

#[test]
fn a_model_that_turns_up_rebuilds_what_needs_it() {
    let mut scene = scene();
    scene.shelf.remove("b.p3d");
    let first = scene.bake(&PARTS);
    assert_eq!(first.gaps, [gap("b.p3d", GapReason::Missing)]);
    scene.install.put("game/more.pbo", "m", &[("b.p3d", b"")]);
    let found = scene.install.path("game/more.pbo");
    // It looks like a missing one, so the part `models` alone could not tell.
    let nothing = model(([0.0; 3], [0.0; 3]), &[], &[]);
    scene.shelf.add("b.p3d", found, Some(nothing));
    let second = scene.bake(&PARTS);
    assert_eq!(
        (second.built, second.kept),
        (FROM_MODELS.into(), OTHERS.into())
    );
    assert_eq!(second.gaps, []);
}

#[test]
fn a_mod_that_replaces_a_model_is_noticed() {
    let mut scene = scene();
    scene.bake(&PARTS);
    scene.install.put("mod/better.pbo", "b", &[("b.p3d", b"")]);
    let better = scene.install.path("mod/better.pbo");
    scene.shelf.add("b.p3d", better, Some(model(BOX, &[], &[])));
    let bake = || scene.install.bake_from(&WITH_MOD, &scene.shelf, &PARTS);
    assert_eq!(bake().unwrap().built, FROM_MODELS);
    assert_eq!(bake().unwrap().built, []);
}

#[test]
fn a_mod_that_does_not_change_the_terrain_rebuilds_nothing() {
    let scene = scene();
    let class = vec![
        Set("model", T("a.p3d")),
        Set("vehicleClass", T("Structures_Military")),
    ];
    let vehicles = || {
        vec![
            Class("Building", "", vec![]),
            Class("Land_A", "Building", vec![]),
        ]
    };
    let game = vec![
        Class("Building", "", vec![]),
        Class("Land_A", "Building", class),
    ];
    let game = vec![Class("CfgVehicles", "", game)];
    scene.install.config(Vec::new(), game);
    assert_eq!(bake(&scene, &GAME), PARTS);
    for speed in [1.0, 2.0] {
        // It adds a class, and writes into those of the world, the building and its parent.
        let mut vehicles = vehicles();
        vehicles.push(Class("Car", "", vec![Set("speed", F(speed))]));
        for class in &mut vehicles {
            let Class(_, _, entries) = class else {
                continue;
            };
            entries.push(Set("armor", F(speed)));
        }
        let world = Class("Isle", "", vec![Set("fog", F(speed))]);
        add_config(
            &scene,
            &[
                Class("CfgVehicles", "", vehicles),
                Class("CfgWorlds", "", vec![world]),
            ],
        );
        assert_eq!(bake(&scene, &WITH_MOD), []);
    }
    assert_eq!(bake(&scene, &GAME), []);
}

#[test]
fn a_mod_that_changes_a_class_is_noticed() {
    let scene = scene();
    let house = |class, kind| {
        let entries = vec![
            Set("model", T("a.p3d")),
            Set("scope", F(2.0)),
            Set("vehicleClass", T(kind)),
        ];
        Class(class, "Building", entries)
    };
    let vehicles = vec![
        Class("Building", "", vec![]),
        house("Land_A", "Structures_Military"),
        house("Land_Long", "Structures_Commercial"),
    ];
    let icon = |name| Class(name, "", vec![Set("icon", T(r"ui\x.paa"))]);
    let game = vec![
        Class("CfgVehicles", "", vehicles),
        Class("RscMapControl", "", vec![icon("Church")]),
    ];
    scene.install.config(Vec::new(), game);
    assert_eq!(bake(&scene, &GAME), PARTS);
    // It hides the first class, so the other counts, which is the game's own.
    let hidden = Class("Land_A", "Building", vec![Set("scope", F(0.0))]);
    let vehicles = vec![Class("Building", "", vec![]), hidden];
    let control = Class("RscMapControl", "", vec![Delete("Church")]);
    add_config(&scene, &[Class("CfgVehicles", "", vehicles), control]);
    let want = [
        SharedPart::Buildings,
        SharedPart::Places,
        SharedPart::Walls,
        SharedPart::Icons,
    ];
    assert_eq!(bake(&scene, &WITH_MOD), want);
}

#[test]
fn mods_in_another_order_are_noticed() {
    let mut scene = scene();
    let folders = ["mod1", "mod2"];
    let pbos = folders.map(|f| {
        let pbo = format!("{f}/{f}.pbo");
        scene.install.put(&pbo, "m", &[("both", f.as_bytes())]);
        scene.install.path(&pbo)
    });
    // Each mod holds both models, so the PBOs behind the terrain stay the same.
    let mut bake = |[a, b]: [usize; 2]| {
        for (name, pbo) in [("a.p3d", a), ("b.p3d", b)] {
            let found = pbos[pbo].clone();
            scene.shelf.add(name, found, Some(model(BOX, &[], &[])));
        }
        let folders = ["game", "mod1", "mod2"];
        let report = scene.install.bake_from(&folders, &scene.shelf, &PARTS);
        report.unwrap().built
    };
    assert_eq!(bake([0, 1]), PARTS);
    assert_eq!(bake([1, 0]), FROM_MODELS);
}

#[test]
fn a_forgotten_mod_does_not_spoil_a_good_pack() {
    let refused = |scene: &Scene, folder: &Path, pbo: &str| {
        let before = content(folder);
        let failed = scene.install.bake_from(&GAME, &scene.shelf, &PARTS);
        let Err(BakeError::Worse { pbos, .. }) = failed else {
            panic!("it must fail without {pbo}");
        };
        let names: Vec<&str> = pbos.iter().map(SourceName::as_str).collect();
        assert_eq!(names, [pbo]);
        assert_eq!(content(folder), before);
    };
    let pack = |scene: &Scene| {
        let good = scene.install.bake_from(&WITH_MOD, &scene.shelf, &PARTS);
        good.unwrap().folder
    };

    let mut scene = self::scene();
    scene.install.put("mod/houses.pbo", "h", &[("b.p3d", b"")]);
    let pbo = scene.install.path("mod/houses.pbo");
    scene.shelf.add("b.p3d", pbo, Some(model(BOX, &[], &[])));
    let folder = pack(&scene);
    scene.shelf.remove("b.p3d");
    refused(&scene, &folder, "houses.pbo");
    // Parts that need no models are still fine.
    let heights = scene.bake(&[SharedPart::Heights]);
    assert_eq!(heights.kept, [SharedPart::Heights]);

    let scene = self::scene();
    let town = Class("Town", "", vec![Set("position", A(vec![F(1.0), F(2.0)]))]);
    let isle = Class("Isle", "", vec![Class("Names", "", vec![town])]);
    add_config(&scene, &[Class("CfgWorlds", "", vec![isle])]);
    let folder = pack(&scene);
    refused(&scene, &folder, "mod_c.pbo");
}

#[test]
fn a_stopped_bake_goes_on_where_it_ended() {
    let scene = scene();
    scene.shelf.fails.set(true);
    let stopped = scene.install.bake_from(&GAME, &scene.shelf, &PARTS);
    assert!(matches!(stopped, Err(BakeError::Terrain(_))));
    scene.shelf.fails.set(false);
    let report = scene.bake(&PARTS);
    assert_eq!(report.kept, [SharedPart::Heights]);
    assert_eq!(report.built, PARTS[1..]);
}

#[test]
fn parts_of_other_tools_stay() {
    let mut scene = scene();
    scene.shelf.remove("b.p3d");
    let first = scene.bake(&PARTS);
    let notes = PartKey::new("x.other.notes", 1).unwrap();
    let packs = scene.install.path("packs");
    let mut other = Extender::open(&packs, &first.terrain, BTreeMap::new(), "other 1").unwrap();
    other
        .add(&notes, "bin", &Origin::default(), |_| Ok(()))
        .unwrap();
    let entry = other.pack().index().part(&notes).unwrap().clone();
    drop(other);
    let found = scene.install.path("game/models.pbo");
    scene.shelf.add("b.p3d", found, Some(model(BOX, &[], &[])));
    assert_eq!(scene.bake(&PARTS).built, FROM_MODELS);
    let pack = Pack::open(&first.folder).unwrap();
    assert_eq!(pack.index().part(&notes), Some(&entry));
    assert!(pack.part(&notes).is_ok());
}

#[test]
fn files_that_cannot_be_used_at_all_are_reported() {
    let scene = scene();
    scene
        .install
        .put("mod/bad.pbo", "bad", &[("config.bin", b"no config")]);
    let report = scene.install.bake_from(&WITH_MOD, &scene.shelf, &PARTS);
    let skipped = report.unwrap().skipped;
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].file, scene.install.path("mod/bad.pbo"));
}

#[cfg(unix)]
#[test]
fn an_oddly_named_pbo_does_not_stop_the_bake() {
    let scene = scene();
    scene.install.put(r"mod/zip\odd.pbo", "odd", &[("x", b"")]);
    assert_eq!(bake(&scene, &WITH_MOD), PARTS);
}

#[test]
fn pbos_of_one_name_are_told_apart() {
    let mut scene = scene();
    let folders = ["game", "mod1", "mod2"];
    scene.install.put("mod2/data.pbo", "other", &[("x", b"")]);
    let mut bake = |content: &[u8], folders: &[&str]| {
        scene
            .install
            .put("mod1/data.pbo", "m", &[("b.p3d", content)]);
        let pbo = scene.install.path("mod1/data.pbo");
        if folders.contains(&"mod1") {
            scene.shelf.add("b.p3d", pbo, Some(model(BOX, &[], &[])));
        } else {
            scene.shelf.remove("b.p3d");
        }
        let report = scene.install.bake_from(folders, &scene.shelf, &PARTS);
        report.map(|r| r.built)
    };
    assert_eq!(bake(b"1", &folders).unwrap(), PARTS);
    assert_eq!(bake(b"2", &folders).unwrap(), FROM_MODELS);
    let forgotten = bake(b"2", &["game", "mod2"]);
    let Err(BakeError::Worse { files, .. }) = forgotten else {
        panic!("it must fail without the first");
    };
    assert_eq!(files, ["b.p3d"]);
}

/// Fails when a bake without the mod does not end with the name of its PBO, or changes the pack.
fn assert_needs_mod(scene: &Scene, folder: &Path, what: &str) {
    let before = content(folder);
    let failed = scene.install.bake_from(&GAME, &scene.shelf, &PARTS);
    let Err(BakeError::Worse { pbos, .. }) = failed else {
        panic!("{what}: it must fail");
    };
    let names: Vec<&str> = pbos.iter().map(SourceName::as_str).collect();
    assert_eq!(names, ["mod_c.pbo"], "{what}");
    assert_eq!(content(folder), before, "{what}");
}

#[test]
fn a_mod_that_only_has_a_say_is_missed_too() {
    let house = |class, scope| {
        let entries = vec![Set("model", T("a.p3d")), Set("scope", F(scope))];
        Class(class, "Building", entries)
    };
    let town = || Class("Town", "", vec![Set("position", A(vec![F(1.0), F(2.0)]))]);
    let vehicles = |entries| Class("CfgVehicles", "", entries);
    let names = |entries| {
        let isle = Class("Isle", "", vec![Class("Names", "", entries)]);
        Class("CfgWorlds", "", vec![isle])
    };
    let mods = [
        ("a class", vehicles(vec![Class("Land", "Land_A", vec![])])),
        ("a hidden class", vehicles(vec![house("Land_A", 0.0)])),
        ("a deleted class", vehicles(vec![Delete("Land_A")])),
        ("a place", names(vec![Class("Village", "Town", vec![])])),
        ("a deleted place", names(vec![Delete("Town")])),
    ];
    for (what, change) in mods {
        let scene = scene();
        let classes = vec![
            Class("Building", "", vec![]),
            house("Land_A", 2.0),
            house("Land_Long", 2.0),
        ];
        let world = vec![Class("Names", "", vec![town()])];
        scene.install.config(world, vec![vehicles(classes)]);
        let mut entries = vec![change];
        add_config(&scene, &entries);
        let good = scene.install.bake_from(&WITH_MOD, &scene.shelf, &PARTS);
        assert_needs_mod(&scene, &good.unwrap().folder, what);
        // Another version of the mod that says the same about the terrain.
        entries.push(Class("Other", "", vec![]));
        add_config(&scene, &entries);
        assert_eq!(bake(&scene, &WITH_MOD), [], "{what}");
    }
}

#[test]
fn files_that_were_fine_and_are_damaged_or_gone_do_not_spoil_a_good_pack() {
    let mut scene = scene();
    let icon = Class("Church", "", vec![Set("icon", T(r"ui\church.paa"))]);
    let roads = vec![Set("newRoadsShape", T(r"isle_r\roads.shp"))];
    let control = Class("RscMapControl", "", vec![icon]);
    scene.install.config(roads, vec![control]);
    let shape = shp(&[&[&[[10.0, 10.0], [20.0, 10.0]]]]);
    let ui = |scene: &Scene, files: &[(&str, &[u8])]| scene.install.put("game/ui.pbo", "ui", files);
    let roads = |scene: &Scene, files: &[(&str, &[u8])]| {
        scene.install.put("game/roads.pbo", "isle_r", files);
    };
    ui(&scene, &[("church.paa", &PAA)]);
    roads(&scene, &[("roads.shp", &shape)]);
    let folder = scene.bake(&PARTS).folder;
    let before = content(&folder);
    let assert_lost = |scene: &Scene, path: &str| {
        let failed = scene.install.bake_from(&GAME, &scene.shelf, &PARTS);
        let Err(BakeError::Worse { files, .. }) = failed else {
            panic!("it must fail without {path}");
        };
        assert_eq!(files, [path]);
        assert_eq!(content(&folder), before);
    };
    for files in [&[("church.paa", &b"no"[..])][..], &[("x", b"")]] {
        ui(&scene, files);
        assert_lost(&scene, r"ui\church.paa");
    }
    ui(&scene, &[("church.paa", &PAA)]);
    for files in [&[("roads.shp", &b"no"[..])][..], &[("x", b"")]] {
        roads(&scene, files);
        assert_lost(&scene, r"isle_r\roads.shp");
    }
    roads(&scene, &[("roads.shp", &shape)]);
    scene.install.put("game/models.pbo", "m", &[("x", b"half")]);
    let pbo = scene.install.path("game/models.pbo");
    scene.shelf.add("b.p3d", pbo, None);
    assert_lost(&scene, "b.p3d");
}

#[test]
fn another_tools_digest_is_no_reason_to_build() {
    let scene = scene();
    let index = scene.bake(&PARTS).folder.join("index.json");
    let text = fs::read_to_string(&index).unwrap();
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    for part in json["parts"].as_array_mut().unwrap() {
        let digest = part["sha256"].clone();
        part["inputs"]["form"] = 99.into();
        part["inputs"]["sha256"] = digest;
    }
    fs::write(&index, json.to_string()).unwrap();
    assert_eq!(bake(&scene, &GAME), []);
    // Its sources still count.
    let pbo = scene.install.path("mod/better.pbo");
    scene.install.put("mod/better.pbo", "b", &[("b.p3d", b"")]);
    let mut scene = scene;
    scene.shelf.add("b.p3d", pbo, Some(model(BOX, &[], &[])));
    assert_eq!(bake(&scene, &WITH_MOD), FROM_MODELS);
}

#[test]
fn another_world_file_in_the_same_pbo_is_noticed() {
    let install = Install::new(&Oprw::default(), Vec::new());
    let old = Oprw::default().bytes();
    let new = Oprw {
        heights: vec![5.0],
        ..Oprw::default()
    };
    let files: [(&str, &[u8]); 2] = [("isle.wrp", &old), ("new.wrp", &new.bytes())];
    install.put("game/world.pbo", "isle", &files);
    install.bake(&[SharedPart::Heights]);
    let isle = Class("Isle", "", vec![Set("worldName", T(r"isle\new.wrp"))]);
    let config = rap(&[Class("CfgWorlds", "", vec![isle])]);
    install.put("game/z.pbo", "z", &[("config.bin", &config)]);
    assert_eq!(
        install.bake(&[SharedPart::Heights]).built,
        [SharedPart::Heights]
    );
}

#[test]
fn the_text_behind_the_digest_stays_the_same() {
    let scene = scene();
    let place = |name, more: Vec<Rap>| {
        let mut entries = vec![Set("position", A(vec![F(1.5), F(2.0)]))];
        entries.extend(more);
        Class(name, "", entries)
    };
    let axis = |x| A(vec![F(x), F(0.08), F(1.0)]);
    let world = vec![
        Class(
            "Names",
            "",
            vec![place("Town", vec![Set("name", T("Town"))])],
        ),
        Set("ilsPosition", A(vec![F(3.0), F(4.0)])),
        Set("ilsDirection", axis(0.0)),
        Set("newRoadsShape", T(r"isle_r\roads.shp")),
    ];
    let house = Class("Land_A", "Building", vec![Set("model", T("a.p3d"))]);
    let church = Class("Church", "", vec![Set("icon", T(r"ui\church.paa"))]);
    let others = vec![
        Class(
            "CfgVehicles",
            "",
            vec![Class("Building", "", vec![]), house],
        ),
        Class("RscMapControl", "", vec![church]),
    ];
    scene.install.config(world, others);
    let folder = scene.bake(&PARTS).folder;
    let pack = Pack::open(&folder).unwrap();
    let digests = PARTS.map(|part| {
        let inputs = pack.index().part(&part.key()).unwrap().inputs().unwrap();
        assert_eq!(inputs.form, 1);
        inputs.sha256.to_string()
    });
    // When this changes, raise `FORM`.
    let all = Digest::of(digests.concat().as_bytes()).to_string();
    assert_eq!(
        all,
        "c747060f37291590d8c2b95fc07310d990646a27e8990a80a475fc69cfc35070"
    );
}
