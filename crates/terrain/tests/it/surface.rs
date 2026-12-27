use arma_terrain::{GameFiles, Surfaces, World};
use tempfile::tempdir;

use crate::common::oprw::Oprw;
use crate::common::pbo::put;
use crate::common::rap::Rap::{Class, Set};
use crate::common::rap::Val::T;
use crate::common::rap::{rap, Rap};

fn surfaces(world: &Oprw, files: &[(&str, &[u8])]) -> Option<Surfaces> {
    let dir = tempdir().unwrap();
    put(dir.path(), "a.pbo", "isle", files);
    let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
    let world = World::parse(&world.bytes()).unwrap();
    world.surfaces(&files).unwrap()
}

fn stage(name: &'static str, texture: &'static str) -> Rap {
    Class(name, "", vec![Set("texture", T(texture))])
}

/// Two samples to a texture cell; the first cell has material 0, the second 1, the others 2.
fn world(slots: &[u8]) -> Oprw {
    let mut cell_materials = [2; 16];
    cell_materials[..2].copy_from_slice(&[0, 1]);
    Oprw {
        samples: [8, 4],
        slots: slots.to_vec(),
        cell_materials,
        materials: vec![r"isle\binary.rvmat", r"isle\text.rvmat", ""],
        ..Oprw::default()
    }
}

fn at(surfaces: &Surfaces, col: u32, row: u32) -> Option<&str> {
    surfaces.at(col, row).map(arma_terrain::GamePath::as_str)
}

#[test]
fn a_sample_gets_the_colour_texture_of_its_slot() {
    let binary = rap(&[
        stage("Stage0", "satellite.paa"),
        stage("Stage1", "mask.paa"),
        stage("Stage2", "filler.paa"),
        stage("Stage3", "grass_nopx.paa"),
        stage("Stage4", r"A3\grass_co.paa"),
        stage("Stage5", ""),
        stage("Stage6", ""),
        stage("Stage7", "rock_nopx.paa"),
        stage("Stage8", r"A3\rock_co.paa"),
    ]);
    let text = br#"class Stage0 { texture = "s"; }; class Stage1 { texture="m"; };
        class Stage2 { texture = "f"; }; class Stage3 { texture = "sand_nopx.paa"; };
        class Stage4 { texture = "a3\sand_co.paa"; };"#;
    let world = world(&[0, 2, 0, 1]);
    let surfaces = surfaces(&world, &[("binary.rvmat", &binary), ("text.rvmat", text)]).unwrap();
    assert_eq!((surfaces.cols(), surfaces.rows()), (8, 4));
    let row: Vec<_> = (0..5).map(|col| at(&surfaces, col, 0)).collect();
    let [grass, rock, sand] = [r"a3\grass_co.paa", r"a3\rock_co.paa", r"a3\sand_co.paa"];
    // Slot 1 of the second material and all of the third are not there.
    assert_eq!(row, [Some(grass), Some(rock), Some(sand), None, None]);
    assert_eq!(at(&surfaces, 0, 1), None);
    assert_eq!(at(&surfaces, 8, 0), None);
    let [grass, rock, sand] = [grass, rock, sand].map(|name| {
        let place = surfaces.textures().iter().position(|t| t.as_str() == name);
        place.and_then(|p| u16::try_from(p).ok())
    });
    assert_eq!(surfaces.indices()[..5], [grass, rock, sand, None, None]);
    assert_eq!(
        (surfaces.textures().len(), surfaces.indices().len()),
        (3, 32)
    );
}

#[test]
fn a_material_that_cannot_be_read_gives_no_texture() {
    let world = world(&[]);
    let sand = br#"texture="s" texture="m" texture="f" texture="n" texture="sand.paa""#;
    let some = surfaces(&world, &[("text.rvmat", sand)]).unwrap();
    assert_eq!((at(&some, 0, 0), at(&some, 2, 0)), (None, Some("sand.paa")));
    assert!(surfaces(&world, &[("other", b"")]).is_none());
}
