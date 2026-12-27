//! What the ground looks like under each height sample.

use std::collections::HashMap;

use arma_file_formats::real_virtuality::wrp::OPRW;

use super::forest::tree_side;
use super::{Grid, World};
use crate::{GameFiles, GamePath, TerrainError};

/// The textures of a material before those of its slots: satellite picture, mask, filler.
const COMMON_TEXTURES: usize = 3;

/// The ground texture under each height sample of a world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Surfaces {
    cols: u32,
    rows: u32,
    textures: Vec<GamePath>,
    /// Per sample a place in `textures`.
    places: Vec<Option<u16>>,
    unreadable: Vec<GamePath>,
}

impl Surfaces {
    /// How many samples lie in a row, from west to east.
    #[must_use]
    pub const fn cols(&self) -> u32 {
        self.cols
    }

    /// How many rows there are, from south to north.
    #[must_use]
    pub const fn rows(&self) -> u32 {
        self.rows
    }

    /// Every colour texture the ground has.
    #[must_use]
    pub fn textures(&self) -> &[GamePath] {
        &self.textures
    }

    /// Per sample its place in [`Surfaces::textures`], row by row from the south-west corner;
    /// `None` where the game's files do not give a texture.
    #[must_use]
    pub fn indices(&self) -> &[Option<u16>] {
        &self.places
    }

    /// The materials that are there and could not be read, or name no colour texture.
    #[must_use]
    pub fn unreadable(&self) -> &[GamePath] {
        &self.unreadable
    }

    /// The colour texture of a sample; `None` outside the world and where the game's files do
    /// not give one.
    #[must_use]
    pub fn at(&self, col: u32, row: u32) -> Option<&GamePath> {
        if col >= self.cols {
            return None;
        }
        let place = u64::from(row) * u64::from(self.cols) + u64::from(col);
        let texture = (*self.places.get(usize::try_from(place).ok()?)?)?;
        self.textures.get(usize::from(texture))
    }
}

/// What a world file says about its ground: a material per texture cell, and per sample which
/// of the material's slots covers it most.
#[derive(Debug, Clone, PartialEq)]
pub struct Ground {
    /// Texture cells in a row and rows of them.
    layers: [usize; 2],
    /// A place in `materials` per texture cell, row by row from the south.
    cells: Vec<u16>,
    materials: Vec<Option<GamePath>>,
    /// Row by row from the south.
    slots: Vec<u8>,
}

impl Ground {
    /// `None` when the file does not say it.
    pub fn new(file: &mut OPRW, grid: &Grid) -> Option<Self> {
        let slots = file.tex_index.take()?;
        let count = |n: u32| usize::try_from(n).ok();
        let layers = [count(grid.layers[0])?, count(grid.layers[1])?];
        let mut cells = vec![0; layers[0] * layers[1]];
        for leaf in file.rvmat_layer_index.leaves(tree_side(grid.layers)) {
            // Each leaf holds two cells of a row, west then east.
            let (pair, _) = leaf.data.as_chunks::<2>();
            let (west, south, side) = (count(leaf.x)?, count(leaf.y)?, count(leaf.size)?);
            for row in south..(south + side).min(layers[1]) {
                for col in 2 * west..(2 * (west + side)).min(layers[0]) {
                    cells[row * layers[0] + col] = u16::from_le_bytes(pair[col % 2]);
                }
            }
        }
        let materials = file.texures.iter();
        Some(Self {
            layers,
            cells,
            materials: materials
                .map(|t| GamePath::new(&t.texture_filename.to_string()).ok())
                .collect(),
            slots,
        })
    }
}

impl World {
    /// The materials the world file names for its ground, see [`World::surfaces`].
    #[must_use]
    pub fn materials(&self) -> Vec<&GamePath> {
        let materials = self.ground.iter().flat_map(|g| &g.materials);
        materials.flatten().collect()
    }

    /// Reads which texture covers the ground under each height sample.
    ///
    /// Materials that are missing or damaged give no texture; the damaged ones are listed in
    /// [`Surfaces::unreadable`]. `None` when the world file names no materials.
    ///
    /// # Errors
    ///
    /// [`TerrainError::Io`] when a PBO cannot be read.
    pub fn surfaces(&self, files: &GameFiles) -> Result<Option<Surfaces>, TerrainError> {
        let named = |g: &&Ground| g.materials.iter().any(Option::is_some);
        let Some(ground) = self.ground.as_ref().filter(named) else {
            return Ok(None);
        };
        let mut textures = Vec::new();
        let mut known = HashMap::new();
        // Per material the texture of each slot, as a place in `textures`.
        let mut materials = Vec::with_capacity(ground.materials.len());
        let mut unreadable = Vec::new();
        for path in &ground.materials {
            let mut found = Vec::new();
            if let Some(path) = path {
                let there = match files.read(path) {
                    Err(TerrainError::Unreadable { .. }) => true,
                    file => file?.is_some_and(|f| {
                        found = colours(&f.bytes);
                        true
                    }),
                };
                if there && found.is_empty() {
                    unreadable.push(path.clone());
                }
            }
            let places = found.into_iter().map(|colour| {
                let colour = colour?;
                let place = *known.entry(colour.clone()).or_insert_with(|| {
                    textures.push(colour);
                    textures.len() - 1
                });
                u16::try_from(place).ok()
            });
            materials.push(places.collect::<Vec<_>>());
        }
        let [cols, rows] = [self.heights.cols, self.heights.rows];
        let [width, height] = [cols, rows].map(|n| n as usize);
        let [layer_cols, layer_rows] = ground.layers;
        let mut places = Vec::with_capacity(ground.slots.len());
        for (row, slots) in ground.slots.chunks(width).enumerate() {
            let first = row * layer_rows / height * layer_cols;
            for (col, slot) in slots.iter().enumerate() {
                let material = ground.cells.get(first + col * layer_cols / width);
                let slots = material.and_then(|m| materials.get(usize::from(*m)));
                places.push(slots.and_then(|s| *s.get(usize::from(*slot))?));
            }
        }
        Ok(Some(Surfaces {
            cols,
            rows,
            textures,
            places,
            unreadable,
        }))
    }
}

/// The colour texture of each slot of a material, `None` for a slot without one.
fn colours(material: &[u8]) -> Vec<Option<GamePath>> {
    let textures = textures(material);
    // Each slot has a normal map, then the colours.
    let slots = textures.get(COMMON_TEXTURES..).unwrap_or_default();
    let pairs = slots.as_chunks::<2>().0.iter();
    pairs
        .map(|[_, colour]| GamePath::new(colour).ok())
        .collect()
}

/// Every value of `texture` in a material, binary (a name and a text, each closed by a 0) or
/// written out (`texture = "…";`), in the order of the file.
fn textures(material: &[u8]) -> Vec<String> {
    const KEY: &[u8] = b"texture";
    let mut found = Vec::new();
    let mut rest = material;
    while let Some(at) = rest.windows(KEY.len()).position(|w| w == KEY) {
        rest = &rest[at + KEY.len()..];
        let (value, end) = if let Some(value) = rest.strip_prefix(b"\0") {
            (value, 0)
        } else {
            let value = rest.trim_ascii_start();
            let value = value.strip_prefix(b"=").map(<[u8]>::trim_ascii_start);
            match value.and_then(|v| v.strip_prefix(b"\"")) {
                Some(value) => (value, b'"'),
                None => continue,
            }
        };
        if let Some(value) = value.split(|&b| b == end).next() {
            found.push(String::from_utf8_lossy(value).into_owned());
        }
    }
    found
}
