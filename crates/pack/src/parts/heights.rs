//! The part `heights`: the terrain's height grid.

use std::fs::File;
use std::ops::Range;
use std::path::Path;

use arrow_array::types::Float32Type;
use arrow_schema::DataType;

use crate::error::PackError;
use crate::table::{floats, numbers, write, Area, PartId, Table, BLOCK_M};

pub(crate) const PART: PartId = PartId {
    name: "heights",
    version: 1,
};

/// The most samples a side has. The largest terrains have about half as many.
const MAX_SIDE: u32 = 16_384;

/// The terrain's heights at the corners of a square grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Heights {
    cols: u32,
    rows: u32,
    spacing_m: f32,
    samples: Vec<f32>,
}

/// The heights round an area.
#[derive(Debug, Clone, PartialEq)]
pub struct HeightWindow {
    col0: u32,
    row0: u32,
    cols: u32,
    rows: u32,
    samples: Vec<f32>,
}

fn grid_name(cols: u32, rows: u32, spacing_m: f32) -> String {
    format!("height grid {cols} x {rows} every {spacing_m} m")
}

fn check_grid(cols: u32, rows: u32, spacing_m: f32) -> Result<(), PackError> {
    let sides = 2..=MAX_SIDE;
    if sides.contains(&cols) && sides.contains(&rows) && spacing_m.is_finite() && spacing_m > 0.0 {
        Ok(())
    } else {
        let why = format!("2 to {MAX_SIDE} samples a side, spacing over 0");
        Err(PackError::invalid(grid_name(cols, rows, spacing_m), why))
    }
}

impl Heights {
    /// Takes heights in metres over the sea, row by row from the south-west corner.
    ///
    /// # Errors
    ///
    /// [`PackError::Invalid`] unless both sides have 2 to 16,384 samples, the spacing is over 0 and there
    /// is one height per sample; [`PackError::BadRow`] for a height that is no number.
    pub fn new(cols: u32, rows: u32, spacing_m: f32, samples: Vec<f32>) -> Result<Self, PackError> {
        check_grid(cols, rows, spacing_m)?;
        if u64::from(cols) * u64::from(rows) != samples.len() as u64 {
            let why = format!("{} heights do not fill it", samples.len());
            return Err(PackError::invalid(grid_name(cols, rows, spacing_m), why));
        }
        if let Some(row) = samples.iter().position(|h| !h.is_finite()) {
            return Err(PackError::BadRow {
                part: PART.name,
                row,
                why: "a height that is no number".into(),
            });
        }
        Ok(Self {
            cols,
            rows,
            spacing_m,
            samples,
        })
    }

    /// The samples from west to east.
    #[must_use]
    pub const fn cols(&self) -> u32 {
        self.cols
    }

    /// The samples from south to north.
    #[must_use]
    pub const fn rows(&self) -> u32 {
        self.rows
    }

    /// The metres between two samples.
    #[must_use]
    pub const fn spacing_m(&self) -> f32 {
        self.spacing_m
    }

    /// The heights, row by row from the south-west corner.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Writes the part's file.
    ///
    /// # Errors
    ///
    /// [`PackError::Invalid`] when the file cannot be written.
    pub fn write(&self, file: &mut File) -> Result<(), PackError> {
        let blocks = Blocks::new(self.cols, self.rows, cells_per_block(self.spacing_m));
        let ordered = blocks
            .runs()
            .flat_map(|(_, run)| self.samples[run].iter().copied());
        let metadata = [
            ("cols", self.cols.to_string()),
            ("rows", self.rows.to_string()),
            ("spacing_m", self.spacing_m.to_string()),
            ("block_cells", blocks.side.to_string()),
        ];
        write(
            file,
            PART,
            vec![floats("h", ordered)],
            blocks.starts(),
            metadata.map(|(k, v)| (k.to_owned(), v)).into(),
        )
    }

    /// Reads the whole grid.
    ///
    /// # Errors
    ///
    /// [`PackError::Io`] when the file cannot be opened, [`PackError::Invalid`] when it is no such part.
    pub fn read(path: &Path) -> Result<Self, PackError> {
        let (table, blocks, spacing_m) = open(path)?;
        let mut samples = vec![0.0; blocks.len()];
        let mut runs = blocks.runs();
        let mut run = 0..0;
        table.read(None, |_, batch| {
            let mut from = numbers::<Float32Type>(batch, 0)?;
            while !from.is_empty() {
                if run.is_empty() {
                    run = runs.next().map_or(0..0, |(_, r)| r);
                }
                let (now, later) = from.split_at(run.len().min(from.len()));
                samples[run.start..run.start + now.len()].copy_from_slice(now);
                run.start += now.len();
                from = later;
            }
            Ok(())
        })?;
        Self::new(blocks.cols, blocks.rows, spacing_m, samples)
    }

    /// Reads the samples needed to know the height everywhere in `area`.
    ///
    /// The window is empty when the area lies outside the grid.
    ///
    /// # Errors
    ///
    /// As [`Heights::read`].
    pub fn read_area(path: &Path, area: &Area) -> Result<HeightWindow, PackError> {
        let (table, blocks, spacing_m) = open(path)?;
        let across = touched(area.x0, area.x1, spacing_m, blocks.cols);
        let up = touched(area.y0, area.y1, spacing_m, blocks.rows);
        if across.is_empty() || up.is_empty() {
            return Ok(HeightWindow {
                col0: 0,
                row0: 0,
                cols: 0,
                rows: 0,
                samples: Vec::new(),
            });
        }
        let width = across.len();
        let mut samples = vec![0.0; width * up.len()];
        // Every piece of a grid row inside the window: its rows in the file and its place.
        let mut pieces = Vec::new();
        for (at, row, held) in blocks.runs_touching(&across, &up) {
            if !up.contains(&row) {
                continue;
            }
            let (from, to) = (held.start.max(across.start), held.end.min(across.end));
            let place = (row - up.start) as usize * width + (from - across.start) as usize;
            let at = at + (from - held.start) as usize;
            pieces.push((at..at + (to - from) as usize, place));
        }
        let groups = table.groups();
        let only = (0..groups.len())
            .filter(|g| {
                let after = pieces.partition_point(|(p, _)| p.end <= groups[*g].start);
                pieces
                    .get(after)
                    .is_some_and(|(p, _)| p.start < groups[*g].end)
            })
            .collect();
        table.read(Some(only), |first, batch| {
            let held = numbers::<Float32Type>(batch, 0)?;
            let end = first + held.len();
            let next = pieces.partition_point(|(p, _)| p.end <= first);
            if let Some(i) = held.iter().position(|h| !h.is_finite()) {
                return Err(PART.bad_row(first + i, "a height that is no number"));
            }
            for (piece, place) in pieces[next..].iter().take_while(|(p, _)| p.start < end) {
                let (a, b) = (piece.start.max(first), piece.end.min(end));
                let to = place + a - piece.start;
                samples[to..to + b - a].copy_from_slice(&held[a - first..b - first]);
            }
            Ok(())
        })?;
        Ok(HeightWindow {
            col0: across.start,
            row0: up.start,
            cols: across.end - across.start,
            rows: up.end - up.start,
            samples,
        })
    }
}

impl HeightWindow {
    /// The grid column of the window's western samples.
    #[must_use]
    pub const fn col0(&self) -> u32 {
        self.col0
    }

    /// The grid row of the window's southern samples.
    #[must_use]
    pub const fn row0(&self) -> u32 {
        self.row0
    }

    /// The samples from west to east.
    #[must_use]
    pub const fn cols(&self) -> u32 {
        self.cols
    }

    /// The samples from south to north.
    #[must_use]
    pub const fn rows(&self) -> u32 {
        self.rows
    }

    /// The heights, row by row from the window's south-west corner.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }
}

/// Opens the part's file and reads what it says about the grid.
fn open(path: &Path) -> Result<(Table, Blocks, f32), PackError> {
    let table = Table::open(path, PART, &[("h", DataType::Float32)])?;
    let number = |key: &str| {
        let text = table.metadata(key);
        text.and_then(|t| t.parse::<u32>().ok())
            .ok_or_else(|| table.broken(format!("no whole number {key}")))
    };
    let blocks = Blocks::new(number("cols")?, number("rows")?, number("block_cells")?);
    let spacing_m = table
        .metadata("spacing_m")
        .and_then(|t| t.parse::<f32>().ok())
        .filter(|s| s.is_finite() && *s > 0.0)
        .ok_or_else(|| table.broken("no spacing_m over 0"))?;
    check_grid(blocks.cols, blocks.rows, spacing_m).map_err(|e| table.broken(e.to_string()))?;
    if blocks.side == 0 || u64::from(blocks.cols) * u64::from(blocks.rows) != table.rows() as u64 {
        return Err(table.broken("its rows do not fill the grid it names"));
    }
    Ok((table, blocks, spacing_m))
}

/// The samples along one side needed for the heights between `from` and `to` metres.
fn touched(from: f32, to: f32, spacing_m: f32, samples: u32) -> Range<u32> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a cast keeps to the range of u32, which is what is wanted here"
    )]
    let index = |v: f32| v as u32;
    let first = index((from / spacing_m).floor());
    let last = index((to / spacing_m).ceil());
    if to < 0.0
        || first >= samples
        || (first == samples - 1 && from > first_metre(first, spacing_m))
    {
        0..0
    } else {
        first..last.min(samples - 1) + 1
    }
}

/// Where a sample lies along its side, in metres.
#[expect(
    clippy::cast_precision_loss,
    reason = "a grid has far fewer than 2^24 samples a side"
)]
fn first_metre(sample: u32, spacing_m: f32) -> f32 {
    sample as f32 * spacing_m
}

/// The samples along the side of an area block.
fn cells_per_block(spacing_m: f32) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "both numbers are over 0, and a cast keeps to the range of u32"
    )]
    let cells = (BLOCK_M / spacing_m) as u32;
    cells.max(1)
}

/// The order of a grid's samples in the file: block by block, row by row inside each.
struct Blocks {
    cols: u32,
    rows: u32,
    side: u32,
}

impl Blocks {
    const fn new(cols: u32, rows: u32, side: u32) -> Self {
        Self { cols, rows, side }
    }

    const fn len(&self) -> usize {
        self.cols as usize * self.rows as usize
    }

    /// The grid rows and columns of each block.
    fn each(&self) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + use<> {
        let (cols, rows, side) = (self.cols as usize, self.rows as usize, self.side as usize);
        (0..rows).step_by(side).flat_map(move |r| {
            (0..cols)
                .step_by(side)
                .map(move |c| (r..(r + side).min(rows), c..(c + side).min(cols)))
        })
    }

    /// The row in the file at which each block starts.
    fn starts(&self) -> impl Iterator<Item = usize> + use<> {
        self.each().scan(0, |at, (rows, cols)| {
            let start = *at;
            *at += rows.len() * cols.len();
            Some(start)
        })
    }

    /// The stretches of samples in the blocks that touch a window, in the file's order: each with
    /// its row in the file, its grid row and its grid columns.
    fn runs_touching(
        &self,
        across: &Range<u32>,
        up: &Range<u32>,
    ) -> impl Iterator<Item = (usize, u32, Range<u32>)> + use<> {
        let Self { cols, rows, side } = *self;
        let blocks = |r: &Range<u32>| r.start / side..r.end.div_ceil(side);
        let (across, up) = (blocks(across), blocks(up));
        up.flat_map(move |r| across.clone().map(move |c| (r * side, c * side)))
            .flat_map(move |(south, west)| {
                let north = south.saturating_add(side).min(rows);
                let east = west.saturating_add(side).min(cols);
                let before =
                    south as usize * cols as usize + west as usize * (north - south) as usize;
                (south..north).map(move |row| {
                    let at = before + (row - south) as usize * (east - west) as usize;
                    (at, row, west..east)
                })
            })
    }

    /// Each stretch of samples that is unbroken in file and grid: its row in the file, and its
    /// place in the grid.
    fn runs(&self) -> impl Iterator<Item = (usize, Range<usize>)> + use<> {
        let width = self.cols as usize;
        self.each()
            .flat_map(move |(rows, cols)| {
                rows.map(move |r| r * width + cols.start..r * width + cols.end)
            })
            .scan(0, |at, run| {
                let start = *at;
                *at += run.len();
                Some((start, run))
            })
    }
}
