//! The part `forest`: the cells of the game's forest grid with their densities.

use arma_terrain_pack::{Forest, Shape};

use super::Built;
use crate::facts::Facts;

pub fn forest(facts: &Facts<'_>) -> Built<'static> {
    let Some(grid) = facts.world.forest() else {
        return Built::flat(Vec::<Forest>::new());
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "a terrain has far fewer than 2^24 cells a side"
    )]
    let point = |col: u32, row: u32| [col as f32 * grid.cell_m(), row as f32 * grid.cell_m()];
    let cells = grid.cells().iter().map(|cell| {
        let (west, south) = (cell.col, cell.row);
        let (east, north) = (west + 1, south + 1);
        let ring = vec![
            point(west, south),
            point(east, south),
            point(east, north),
            point(west, north),
        ];
        Forest {
            shape: Shape::Area(vec![ring]),
            corners: cell.corners,
        }
    });
    Built::flat(cells.collect())
}
