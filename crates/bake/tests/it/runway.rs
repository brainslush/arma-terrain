use arma_terrain_bake::Report;
use arma_terrain_pack::{GapReason, Place, PlaceKind, Shape, SharedPart};
use arma_terrain_testkit::oprw::Oprw;
use arma_terrain_testkit::rap::Rap::{Class, Set};
use arma_terrain_testkit::rap::Val::{A, F, T};
use arma_terrain_testkit::rap::{rap, Val};

use crate::common::{gap, rows, Install};

fn list(numbers: &[f32]) -> Val {
    A(numbers.iter().copied().map(F).collect())
}

/// A world of 15 by 15 samples 20 m apart. Aircraft come in from the east and touch down at
/// 220, 100. Also gives the runways.
fn bake(paved: impl Fn(u8, u8) -> bool, taxi: &[f32], material: bool) -> (Vec<Place>, Report) {
    let samples = (0..15).flat_map(|row| (0..15).map(move |col| (col, row)));
    let world = Oprw {
        samples: [15, 15],
        cell_m: 75.0,
        materials: vec![r"isle_d\ground.rvmat"],
        slots: samples
            .map(|(col, row)| u8::from(paved(col, row)))
            .collect(),
        ..Oprw::default()
    };
    let axis = vec![
        Set("ilsPosition", list(&[220.0, 100.0])),
        Set("ilsDirection", list(&[1.0, 0.08, 0.0])),
        Set("ilsTaxiIn", list(taxi)),
    ];
    let install = Install::new(&world, axis);
    if material {
        let stages = [
            ("Stage0", "satellite.paa"),
            ("Stage1", "mask.paa"),
            ("Stage2", "filler.paa"),
            ("Stage3", "n.paa"),
            ("Stage4", r"a3\grass_co.paa"),
            ("Stage5", "n.paa"),
            ("Stage6", r"concrete\Runway_01_co.paa"),
        ];
        let stages =
            stages.map(|(name, texture)| Class(name, "", vec![Set("texture", T(texture))]));
        install.put(
            "game/data.pbo",
            "isle_d",
            &[("ground.rvmat", &rap(&stages))],
        );
    }
    let report = install.bake(&[SharedPart::Places]);
    let mut places: Vec<Place> = rows(&report, SharedPart::Places);
    places.retain(|p| p.kind == PlaceKind::Runway);
    (places, report)
}

/// A runway from east to west.
fn runway([east, west]: [f32; 2], [south, north]: [f32; 2]) -> Place {
    let ring = vec![[east, south], [east, north], [west, north], [west, south]];
    Place {
        shape: Shape::Area(vec![ring]),
        kind: PlaceKind::Runway,
        name: String::new(),
        detail: String::new(),
        size: [(north - south) / 2.0, (east - west) / 2.0],
        angle: 270.0,
    }
}

/// Three rows of samples.
fn strip(col: u8, row: u8) -> bool {
    (2..=12).contains(&col) && (4..=6).contains(&row)
}

#[test]
fn a_runway_is_the_paved_ground_along_the_axis() {
    // Walks 190 m ahead and 20 m back, 20 m to the right and 30 m to the left, in steps of 10 m.
    let (found, report) = bake(strip, &[], true);
    assert_eq!(found, [runway([245.0, 25.0], [65.0, 125.0])]);
    assert_eq!(report.gaps, []);
}

#[test]
fn a_runway_ends_where_a_narrow_taxiway_goes_on() {
    let (found, _) = bake(
        |col, row| strip(col, row) || (row == 5 && col < 2),
        &[],
        true,
    );
    // The last place, every 8 m from 20 m behind the touchdown point, that is wide lies 188 m
    // ahead of it.
    assert_eq!(found[0].shape, runway([245.0, 28.0], [65.0, 125.0]).shape);
}

#[test]
fn without_paved_ground_the_taxi_routes_give_the_runway() {
    let grass = |_, _| false;
    let (found, _) = bake(grass, &[80.0, 110.0, 60.0, 140.0], true);
    assert_eq!(found, [runway([220.0, 80.0], [85.0, 115.0])]);
    let (none, _) = bake(grass, &[121.0, 100.0, 60.0, 140.0], true);
    assert_eq!(none, []);
}

#[test]
fn a_missing_ground_material_is_a_gap() {
    let (found, report) = bake(strip, &[], false);
    assert_eq!(found, []);
    let missing = gap(r"isle_d\ground.rvmat", GapReason::Missing);
    assert_eq!(report.gaps, [missing]);
}
