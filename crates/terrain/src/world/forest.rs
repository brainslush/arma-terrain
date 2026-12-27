//! Where the game's map shows forest.

use arma_file_formats::real_virtuality::wrp::{MapData, QuadTreeSpan, OPRW};

use super::Grid;

/// The kind of map entry that holds the tree density of one cell.
const FOREST: u32 = 25;
/// The mean density from which the game's map shows a cell as forest.
const DENSE: f32 = 1.0;

/// A cell of the forest grid that has trees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForestCell {
    /// The column, from the west.
    pub col: u32,
    /// The row, from the south.
    pub row: u32,
    /// How dense the trees are at the south-west, south-east, north-west and north-east corner.
    pub corners: [f32; 4],
}

impl ForestCell {
    /// Whether the game's map shows it as forest.
    #[must_use]
    pub fn dense(&self) -> bool {
        self.corners.iter().sum::<f32>() / 4.0 >= DENSE
    }
}

/// The forest of a world, in square cells. Cells without trees are not listed.
#[derive(Debug, Clone, PartialEq)]
pub struct ForestGrid {
    cell_m: f32,
    cells: Vec<ForestCell>,
}

impl ForestGrid {
    /// The width of a cell in metres.
    #[must_use]
    pub const fn cell_m(&self) -> f32 {
        self.cell_m
    }

    /// The cells that have trees.
    #[must_use]
    pub fn cells(&self) -> &[ForestCell] {
        &self.cells
    }
}

/// The forest grid; `None` when there is none, or when the lengths of the entries do not add up
/// to the stored one, so that their places cannot be trusted.
pub fn grid(file: &OPRW, grid: &Grid) -> Option<ForestGrid> {
    let entries = &file.map_infos;
    let total = entries
        .iter()
        .try_fold(0_u32, |at, entry| at.checked_add(entry.byte_len()))?;
    if total != file.size_of_map_info {
        return None;
    }
    // Per cell, where its first entry starts.
    let starts = file.map_object_offsets.leaves(tree_side(grid.layers));
    let mut cells = Vec::new();
    let mut at = 0;
    for entry in entries {
        let start = at;
        at += entry.byte_len();
        if let (FOREST, MapData::MapType3 { floats, .. }) = (entry.id, &entry.data) {
            let corners = floats.as_slice().try_into().ok();
            let cell = corners.zip(owner(&starts, start));
            cells.extend(cell.and_then(|(corners, leaf)| {
                let inside = leaf.size == 1 && leaf.x < grid.layers[0] && leaf.y < grid.layers[1];
                inside.then_some(ForestCell {
                    col: leaf.x,
                    row: leaf.y,
                    corners,
                })
            }));
        }
    }
    (!cells.is_empty()).then_some(ForestGrid {
        cell_m: grid.cell_m,
        cells,
    })
}

/// The cell of the entry at `start`: the last one that starts there or before. An empty cell
/// starts where the next one does, so it is never the last.
fn owner(starts: &[QuadTreeSpan], start: u32) -> Option<&QuadTreeSpan> {
    let after = starts.partition_point(|leaf| leaf.value_u32() <= start);
    starts.get(after.checked_sub(1)?)
}

/// How many cells a tree over the grid is wide: a power of four.
pub fn tree_side(layers: [u32; 2]) -> u32 {
    let widest = layers[0].max(layers[1]);
    let mut side = 1;
    // Ends: a grid is at most `MAX_SIDE` wide.
    while side < widest {
        side *= 4;
    }
    side
}
