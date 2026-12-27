//! The part `forest`: neighbouring cells of one density as one area.

use std::collections::{BTreeMap, BTreeSet};

use arma_terrain_pack::{Forest, ForestDensity, Shape};

use super::Built;
use crate::facts::Facts;

/// A corner between cells, or a cell by its south-west corner: column, row.
type At = (u32, u32);

pub fn forest(facts: &Facts<'_>) -> Built<'static> {
    let mut rows = Vec::new();
    if let Some(grid) = facts.world.forest() {
        // Whether each cell is dense, until it belongs to an area.
        let cells = grid.cells().iter();
        let mut cells: BTreeMap<At, bool> = cells.map(|c| ((c.col, c.row), c.dense())).collect();
        while let Some((&first, &dense)) = cells.first_key_value() {
            let area = area(&mut cells, first, dense);
            #[expect(
                clippy::cast_precision_loss,
                reason = "a terrain has far fewer than 2^24 cells a side"
            )]
            let point = |(col, row): At| [col as f32 * grid.cell_m(), row as f32 * grid.cell_m()];
            let rings = rings(&area).into_iter();
            rows.push(Forest {
                shape: Shape::Area(rings.map(|r| r.into_iter().map(point).collect()).collect()),
                density: if dense {
                    ForestDensity::Dense
                } else {
                    ForestDensity::Sparse
                },
            });
        }
    }
    Built::flat(rows)
}

/// Takes out the cells of one density that hang together with `first` by their sides.
fn area(cells: &mut BTreeMap<At, bool>, first: At, dense: bool) -> BTreeSet<At> {
    let mut area = BTreeSet::new();
    let mut open = vec![first];
    while let Some(cell @ (col, row)) = open.pop() {
        if cells.get(&cell) != Some(&dense) {
            continue;
        }
        cells.remove(&cell);
        area.insert(cell);
        open.extend([(col + 1, row), (col, row + 1)]);
        open.extend(col.checked_sub(1).map(|col| (col, row)));
        open.extend(row.checked_sub(1).map(|row| (col, row)));
    }
    area
}

/// The borders of an area: the one around it, then its holes.
fn rings(area: &BTreeSet<At>) -> Vec<Vec<At>> {
    // The sides with another area beyond, each with this one on its left, by where they start.
    let mut sides: BTreeMap<At, Vec<At>> = BTreeMap::new();
    let holds =
        |col: Option<u32>, row: Option<u32>| col.zip(row).is_some_and(|cell| area.contains(&cell));
    for &(col, row) in area {
        let (east, north) = (col + 1, row + 1);
        let mut side = |beyond: bool, from: At, to: At| {
            if !beyond {
                sides.entry(from).or_default().push(to);
            }
        };
        side(
            holds(Some(col), row.checked_sub(1)),
            (col, row),
            (east, row),
        );
        side(holds(Some(east), Some(row)), (east, row), (east, north));
        side(holds(Some(col), Some(north)), (east, north), (col, north));
        side(
            holds(col.checked_sub(1), Some(row)),
            (col, north),
            (col, row),
        );
    }
    let mut rings = Vec::new();
    while let Some((&start, _)) = sides.first_key_value() {
        // Goes on until a corner is met again. The way since then is a ring, so that no ring
        // touches itself where two cells meet at a corner only.
        let mut way = vec![start];
        while let Some(&at) = way.last() {
            let Some(next) = sides.get_mut(&at).and_then(Vec::pop) else {
                break;
            };
            if sides.get(&at).is_some_and(Vec::is_empty) {
                sides.remove(&at);
            }
            if let Some(met) = way.iter().position(|p| *p == next) {
                rings.push(corners(&way[met..]));
                way.truncate(met + 1);
            } else {
                way.push(next);
            }
        }
    }
    // Only the ring around the area runs against the clock.
    rings.sort_by_key(|ring| !against_clock(ring));
    rings
}

/// The ring without the points on its straight sides.
fn corners(ring: &[At]) -> Vec<At> {
    let n = ring.len();
    let turns = |i: &usize| {
        let (before, at, after) = (ring[(i + n - 1) % n], ring[*i], ring[(i + 1) % n]);
        !(before.0 == at.0 && at.0 == after.0 || before.1 == at.1 && at.1 == after.1)
    };
    (0..n).filter(turns).map(|i| ring[i]).collect()
}

fn against_clock(ring: &[At]) -> bool {
    let next = ring.iter().cycle().skip(1);
    let twice: i64 = ring
        .iter()
        .zip(next)
        .map(|(a, b)| i64::from(a.0) * i64::from(b.1) - i64::from(b.0) * i64::from(a.1))
        .sum();
    twice > 0
}
