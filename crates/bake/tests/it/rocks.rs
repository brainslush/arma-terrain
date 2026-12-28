use arma_terrain_bake::Report;
use arma_terrain_pack::{Rock, RockArea, Shape, SharedPart};
use arma_terrain_testkit::oprw::{Matrix, Oprw};
use proptest::prelude::*;

use crate::common::{at, rows, turned};
use crate::shelf::{model, Box3, Scene};

const NAMES: [&str; 12] = [
    "a.p3d", "b.p3d", "c.p3d", "d.p3d", "e.p3d", "f.p3d", "g.p3d", "h.p3d", "i.p3d", "j.p3d",
    "k.p3d", "l.p3d",
];

/// Objects of these solid pieces and with this `map`, each with a model of its own.
///
/// The heights are 4 by 4 samples, 32 m apart, row by row from the south.
fn scene(map: &str, heights: Vec<f32>, objects: &[(&[Box3], Matrix)]) -> Scene {
    let world = Oprw {
        heights,
        objects: (0..).zip(objects).map(|(i, o)| (i, i, o.1)).collect(),
        ..Oprw::default()
    };
    let models = NAMES.iter().zip(objects).map(|(name, (pieces, _))| {
        let whole = pieces.iter().fold(pieces[0], |all, piece| {
            (
                std::array::from_fn(|i| all.0[i].min(piece.0[i])),
                std::array::from_fn(|i| all.1[i].max(piece.1[i])),
            )
        });
        (*name, model(whole, &[("map", map)], pieces))
    });
    Scene::new(world, models.collect())
}

fn bake_as(map: &str, heights: Vec<f32>, objects: &[(&[Box3], Matrix)]) -> (Vec<Rock>, Report) {
    let scene = scene(map, heights, objects);
    let report = scene.bake(&[SharedPart::Rocks]);
    (rows(&report, SharedPart::Rocks), report)
}

/// Bakes the areas of rocks of one solid piece each.
fn bake_areas(rocks: &[Box3], place: [f32; 3]) -> Vec<RockArea> {
    let rocks = rocks.iter().map(|r| (std::slice::from_ref(r), at(place)));
    let scene = scene("rock", Vec::new(), &rocks.collect::<Vec<_>>());
    rows(&scene.bake(&[SharedPart::RockAreas]), SharedPart::RockAreas)
}

/// Bakes rocks given by their solid pieces in world metres.
fn bake(heights: Vec<f32>, rocks: &[&[Box3]]) -> (Vec<Rock>, Report) {
    let objects: Vec<(&[Box3], Matrix)> = rocks.iter().map(|r| (*r, at([0.0; 3]))).collect();
    bake_as("rock", heights, &objects)
}

/// A box over these ranges from west to east, from south to north and of heights.
const fn block(x: [f32; 2], y: [f32; 2], z: [f32; 2]) -> Box3 {
    ([x[0], y[0], z[0]], [x[1], y[1], z[1]])
}

const TALL: [f32; 2] = [0.0, 3.0];
const SQUARE: Box3 = block([20.0, 24.0], [20.0, 24.0], TALL);

/// The corners of a rectangle against the clock from the south-west.
const fn rectangle(x: [f32; 2], y: [f32; 2]) -> [[f32; 2]; 4] {
    [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]]
}

fn ring(rock: &Rock) -> &[[f32; 2]] {
    outside(&rock.shape)
}

fn outside(shape: &Shape) -> &[[f32; 2]] {
    match shape {
        Shape::Area(rings) => &rings[0],
        other => panic!("no area: {other:?}"),
    }
}

/// Whether the outline has these corners, to 5 cm, from any of them on.
fn same_ring(rock: &Rock, want: &[[f32; 2]]) -> bool {
    let found = ring(rock);
    let near = |a: &[f32; 2], b: &[f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.05;
    found.len() == want.len()
        && (0..want.len()).any(|from| {
            let want = want.iter().cycle().skip(from);
            found.iter().zip(want).all(|(a, b)| near(a, b))
        })
}

fn left_out(report: &Report) -> usize {
    report.left_out.get("rocks").copied().unwrap_or(0)
}

#[test]
fn a_rock_is_cut_a_metre_above_the_ground() {
    let (found, _) = bake(Vec::new(), &[&[SQUARE]]);
    assert_eq!(found.len(), 1);
    let rock = &found[0];
    let want = rectangle([20.0, 24.0], [20.0, 24.0]);
    assert!(same_ring(rock, &want), "{rock:?}");
    assert_eq!((rock.rocks, rock.cut_m), (1, 1.0));
    assert_eq!(rock.edges, [0; 4]);

    let piece = [block([1.0, 3.0], [1.0, 2.0], TALL)];
    let (found, _) = bake_as("rock", Vec::new(), &[(&piece, turned([60.0, 60.0, 0.0]))]);
    let want = rectangle([56.0, 58.0], [62.0, 66.0]);
    assert!(same_ring(&found[0], &want), "{found:?}");
}

#[test]
fn the_cut_follows_the_triangles_of_the_ground() {
    let mut heights = vec![0.0; 16];
    heights[5] = 32.0;
    let rock = block([20.0, 28.0], [20.0, 28.0], [0.0, 17.0]);
    let (found, _) = bake(heights, &[&[rock]]);
    let want = [[20.0, 20.0], [28.0, 20.0], [20.0, 28.0]];
    assert!(same_ring(&found[0], &want), "{found:?}");
}

#[test]
fn the_sea_counts_as_ground() {
    let low = block([20.0, 24.0], [20.0, 24.0], [-5.0, 0.8]);
    let (found, _) = bake(vec![-2.0; 16], &[&[low]]);
    // Over the bed it would reach 2.8 m.
    let cuts: Vec<f32> = found.iter().map(|r| r.cut_m).collect();
    assert_eq!(cuts, [0.25]);

    // The shore runs through the triangles at x = 16.
    let shore = [-32.0, 32.0, 32.0, 32.0].repeat(4);
    let rock = block([8.0, 24.0], [8.0, 12.0], [0.0, 1.5]);
    let (found, _) = bake(shore, &[&[rock]]);
    let want = rectangle([8.0, 16.25], [8.0, 12.0]);
    assert!(same_ring(&found[0], &want), "{found:?}");
}

#[test]
fn a_rock_under_water_has_no_outline() {
    let rock = block([20.0, 24.0], [20.0, 24.0], [-5.0, -0.5]);
    let (found, report) = bake(vec![-5.0; 16], &[&[rock]]);
    assert_eq!(found, []);
    assert_eq!(left_out(&report), 0);
}

#[test]
fn small_things_have_no_outline() {
    let small = block([60.0, 60.5], [60.0, 60.3], TALL);
    // Close enough to be joined, were it not so thin.
    let spike = block([24.3, 24.6], [21.0, 21.3], TALL);
    let (found, report) = bake(Vec::new(), &[&[small], &[SQUARE, spike]]);
    assert_eq!(found.len(), 1);
    let want = rectangle([20.0, 24.0], [20.0, 24.0]);
    assert!(same_ring(&found[0], &want), "{found:?}");
    assert_eq!(left_out(&report), 0);
}

#[test]
fn a_thin_rock_keeps_its_outline() {
    let slab = block([20.0, 23.0], [20.0, 20.1], TALL);
    let (found, _) = bake(Vec::new(), &[&[slab]]);
    let want = rectangle([20.0, 23.0], [20.0, 20.1]);
    assert!(same_ring(&found[0], &want), "{found:?}");
}

#[test]
fn only_rocks_have_outlines() {
    let (found, _) = bake_as("house", Vec::new(), &[(&[SQUARE], at([0.0; 3]))]);
    assert_eq!(found, []);
}

#[test]
fn a_rock_at_the_edge_of_the_map_is_cut() {
    let rock = block([94.0, 134.0], [20.0, 24.0], [10.0, 13.0]);
    let (found, _) = bake(vec![10.0; 16], &[&[rock]]);
    let want = rectangle([94.0, 134.0], [20.0, 24.0]);
    assert!(same_ring(&found[0], &want), "{found:?}");
}

#[test]
fn a_rock_placed_beyond_any_map_is_left_out() {
    let place = at([1e30, 50.0, 0.0]);
    let (found, report) = bake_as("rock", Vec::new(), &[(&[SQUARE], place)]);
    assert_eq!(found, []);
    assert_eq!(left_out(&report), 1);
}

#[test]
fn a_rock_wider_than_a_kilometre_is_left_out() {
    let rock = block([0.0, 5000.0], [0.0, 10.0], TALL);
    let (found, report) = bake(Vec::new(), &[&[rock]]);
    assert_eq!(found, []);
    assert_eq!(left_out(&report), 1);
}

/// A tall rock next to [`SQUARE`], from `west` on.
const fn neighbour(west: f32) -> Box3 {
    block([west, 30.0], [20.0, 24.0], TALL)
}

#[test]
fn rocks_closer_than_60_cm_are_one_outline() {
    let (found, _) = bake(Vec::new(), &[&[SQUARE], &[neighbour(24.5)]]);
    assert_eq!(found.len(), 1);
    let want = rectangle([20.0, 30.0], [20.0, 24.0]);
    assert!(same_ring(&found[0], &want), "{found:?}");
    assert_eq!(found[0].rocks, 2);

    let (found, _) = bake(Vec::new(), &[&[SQUARE], &[neighbour(24.7)]]);
    let rocks: Vec<u32> = found.iter().map(|r| r.rocks).collect();
    assert_eq!(rocks, [1, 1]);
}

#[test]
fn each_edge_names_the_nearest_rock() {
    let (found, _) = bake(Vec::new(), &[&[SQUARE], &[neighbour(24.5)]]);
    let ring = ring(&found[0]);
    let corner = |p: &[f32; 2]| (p[0] - 20.0).hypot(p[1] - 20.0) < 0.05;
    let first = ring.iter().position(corner).unwrap();
    let mut edges = found[0].edges.clone();
    edges.rotate_left(first);
    assert_eq!(edges, [1, 1, 1, 0]);
}

/// Four rocks round a yard of 6 by 6 m.
const YARD: [Box3; 4] = [
    block([40.0, 50.0], [40.0, 42.0], TALL),
    block([40.0, 50.0], [48.0, 50.0], TALL),
    block([40.0, 42.0], [42.0, 48.0], TALL),
    block([48.0, 50.0], [42.0, 48.0], TALL),
];

#[test]
fn a_gap_enclosed_by_rock_is_filled() {
    let inside = block([44.0, 46.0], [44.0, 46.0], TALL);
    let [a, b, c, d] = &YARD;
    let one = std::slice::from_ref;
    let rocks = [one(a), one(b), one(c), one(d), one(&inside)];
    let (found, _) = bake(Vec::new(), &rocks);
    assert_eq!(found.len(), 1);
    let want = rectangle([40.0, 50.0], [40.0, 50.0]);
    assert!(same_ring(&found[0], &want), "{found:?}");
    assert_eq!(found[0].rocks, 5);
}

#[test]
fn the_order_of_the_rocks_does_not_matter() {
    let apart = [
        block([20.0, 24.0], [20.0, 23.0], TALL),
        block([24.0, 25.3], [18.7, 24.1], TALL),
        block([25.5, 31.0], [19.9, 21.2], TALL),
        block([22.0, 23.0], [23.2, 27.9], TALL),
        block([30.7, 33.0], [21.4, 29.0], TALL),
    ];
    // The middle of two edges is in both rocks.
    let overlapping = [
        block([20.0, 24.0], [20.0, 23.0], TALL),
        block([22.0, 26.0], [20.0, 23.0], TALL),
    ];
    for rocks in [&apart[..], &overlapping] {
        same_in_any_order(rocks);
    }
}

fn same_in_any_order(rocks: &[Box3]) {
    let one_way: Vec<&[Box3]> = rocks.iter().map(std::slice::from_ref).collect();
    let other_way: Vec<&[Box3]> = one_way.iter().rev().copied().collect();
    let (one, _) = bake(Vec::new(), &one_way);
    let (mut other, _) = bake(Vec::new(), &other_way);
    assert_eq!(one.len(), 1);
    for object in other.iter_mut().flat_map(|r| &mut r.edges) {
        *object = u32::try_from(rocks.len()).unwrap() - 1 - *object;
    }
    assert_eq!(one, other, "{rocks:?}");
}

/// The pieces of each rock, and the height of the cut and the number of rocks of each outline.
type Case<'a> = (&'a [&'a [Box3]], &'a [(f32, u32)]);

#[test]
fn a_low_rock_is_cut_at_25_cm() {
    let low = |x, y| block(x, y, [0.0, 0.6]);
    let square = low([20.0, 24.0], [20.0, 24.0]);
    let beside = low([24.5, 30.0], [20.0, 24.0]);
    let flat = block([20.0, 24.0], [20.0, 24.0], [0.0, 0.2]);
    let inside = low([44.0, 46.0], [44.0, 46.0]);
    let [a, b, c, d] = YARD;
    // Wide enough to count at 1.0 m, too small for an outline of its own there.
    let tip = block([21.0, 21.5], [21.0, 21.2], TALL);
    let table: [Case<'_>; 7] = [
        (&[&[square]], &[(0.25, 1)]),
        (&[&[flat]], &[]),
        (&[&[SQUARE], &[beside]], &[(1.0, 1), (0.25, 1)]),
        (&[&[square], &[beside]], &[(0.25, 2)]),
        (&[&[a], &[b], &[c], &[d], &[inside]], &[(1.0, 4)]),
        (&[&[square, tip]], &[(0.25, 1)]),
        (&[&[square, tip], &[beside]], &[(0.25, 2)]),
    ];
    for (rocks, want) in table {
        let (found, _) = bake(Vec::new(), rocks);
        let found: Vec<(f32, u32)> = found.iter().map(|r| (r.cut_m, r.rocks)).collect();
        assert_eq!(found, want, "{rocks:?}");
    }
}

#[test]
fn only_large_and_high_rocks_are_areas() {
    let wide = |to, z| block([20.0, to], [20.0, 23.0], z);
    let table = [
        (wide(24.8, TALL), 0),
        (wide(25.2, TALL), 1),
        (wide(30.0, [0.0, 0.6]), 0),
    ];
    for (rock, want) in table {
        assert_eq!(bake_areas(&[rock], [0.0; 3]).len(), want, "{rock:?}");
    }
}

#[test]
fn an_area_is_simplified_to_half_a_metre() {
    let rock = block([20.0, 40.0], [20.0, 30.0], TALL);
    let bump = |high: f32| block([28.0, 32.0], [29.0, 30.0 + high], TALL);
    // Half a metre would leave nothing of the first, and too little of the second.
    let narrow = block([20.0, 28.0], [20.0, 20.45], TALL);
    let bar = block([20.0, 34.0], [20.0, 20.6], TALL);
    let step = block([21.0, 33.0], [20.3, 21.05], TALL);
    let table: [(&[Box3], usize); 4] = [
        (&[rock, bump(0.35)], 4),
        (&[rock, bump(1.0)], 8),
        (&[narrow], 4),
        (&[bar, step], 8),
    ];
    for (rocks, corners) in table {
        let found = bake_areas(rocks, [0.0; 3]);
        assert_eq!(found.len(), 1, "{rocks:?}");
        assert_eq!(found[0].rocks as usize, rocks.len());
        assert_eq!(outside(&found[0].shape).len(), corners, "{found:?}");
    }
}

/// Whether two edges of a ring that are not neighbours have a point in common.
fn crosses_itself(ring: &[[f32; 2]]) -> bool {
    let side = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        let [a, b, c] = [a, b, c].map(|p| p.map(f64::from));
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let edge = |i: usize| [ring[i], ring[(i + 1) % ring.len()]];
    // Neighbours share a point, which is on neither side.
    (0..ring.len()).any(|i| {
        (0..i).any(|j| {
            let ([from, to], [start, end]) = (edge(i), edge(j));
            side(from, to, start) * side(from, to, end) < 0.0
                && side(start, end, from) * side(start, end, to) < 0.0
        })
    })
}

/// Bakes slabs in the far east of a large map: east, north, length, width and turn of each.
fn bake_slabs(slabs: &[[f32; 5]]) -> Vec<Rock> {
    let pieces = slabs.iter().map(|[_, _, long, wide, _]| {
        [block(
            [-long / 2.0, long / 2.0],
            [-wide / 2.0, wide / 2.0],
            TALL,
        )]
    });
    let pieces: Vec<[Box3; 1]> = pieces.collect();
    let places = slabs.iter().map(|[east, north, _, _, turn]| {
        let (sin, cos) = turn.sin_cos();
        [
            [cos, 0.0, sin],
            [0.0, 1.0, 0.0],
            [-sin, 0.0, cos],
            [30_000.0 + east, 0.0, 50.0 + north],
        ]
    });
    let rocks: Vec<(&[Box3], Matrix)> = pieces.iter().map(|p| &p[..]).zip(places).collect();
    bake_as("rock", Vec::new(), &rocks).0
}

#[test]
fn rounded_positions_do_not_make_an_outline_cross_itself() {
    // This far east a position is a multiple of 2 mm, which moves the two sides of something thin
    // over each other.
    let block = |east, north| [east, north, 1.5, 1.5, 0.0];
    let table: [&[[f32; 5]]; 8] = [
        &[
            [0.04, 0.66, 1.08, 0.02, 0.22],
            [1.29, 0.97, 0.86, 0.19, 0.25],
        ],
        &[
            [0.22, 1.82, 1.5, 0.02, 2.56],
            [1.16, 0.92, 0.84, 0.29, 0.83],
        ],
        &[
            [0.62, 0.66, 1.17, 0.03, 0.7],
            [1.53, 1.28, 1.14, 0.11, 0.73],
        ],
        &[
            [0.78, 0.48, 1.16, 0.03, 0.59],
            [0.91, 1.5, 1.54, 0.23, 2.71],
        ],
        &[
            [0.84, 0.95, 0.63, 0.02, 0.64],
            [0.45, 0.21, 1.82, 0.17, 2.44],
        ],
        // Two rocks with a hair of rock between them.
        &[
            block(1.0, 1.0),
            [0.476, 1.561, 1.538, 0.002, 2.322],
            [-0.416, 2.738, 1.435, 0.002, 2.11],
            block(-0.784, 3.353),
        ],
        &[
            block(1.0, 1.0),
            [1.069, 1.856, 1.72, 0.003, 1.49],
            [1.128, 3.547, 1.67, 0.001, 1.583],
            block(1.118, 4.381),
        ],
        &[
            block(1.0, 1.0),
            [1.202, 1.618, 1.302, 0.001, 1.255],
            [2.01, 2.891, 1.788, 0.001, 0.824],
            block(2.617, 3.546),
        ],
    ];
    for slabs in table {
        let found = bake_slabs(slabs);
        assert_ne!(found.len(), 0);
        for rock in &found {
            assert!(!crosses_itself(ring(rock)), "{slabs:?}: {rock:?}");
        }
    }
}

/// Thick ones, and slabs so thin that their two sides are within the tolerance.
fn any_rock() -> impl Strategy<Value = Box3> {
    let range = |from: f32, long: std::ops::Range<f32>| {
        (20.0..from, long).prop_map(|(from, long)| [from, from + long])
    };
    let thick = (range(34.0, 0.4..6.0), range(34.0, 0.4..6.0));
    let slab = (range(26.0, 0.7..3.0), range(20.6, 0.02..0.2));
    prop_oneof![thick, slab].prop_map(|(x, y)| block(x, y, TALL))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn an_outline_never_crosses_itself(rocks in prop::collection::vec(any_rock(), 2..12)) {
        let rocks: Vec<&[Box3]> = rocks.iter().map(std::slice::from_ref).collect();
        let (found, _) = bake(Vec::new(), &rocks);
        prop_assert_ne!(found.len(), 0);
        for rock in found {
            prop_assert!(!crosses_itself(ring(&rock)), "{rock:?}");
        }
        let place = at([30_000.0, 0.0, 0.0]);
        let far: Vec<(&[Box3], Matrix)> = rocks.iter().map(|r| (*r, place)).collect();
        let scene = scene("rock", Vec::new(), &far);
        let report = scene.bake(&[SharedPart::RockAreas]);
        for area in rows::<RockArea>(&report, SharedPart::RockAreas) {
            prop_assert!(!crosses_itself(outside(&area.shape)), "{area:?}");
        }
    }
}
