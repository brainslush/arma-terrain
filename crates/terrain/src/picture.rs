//! Pictures (PAA), such as the icons of the game's map.

use std::borrow::Cow;
use std::io::Cursor;

use arma_file_formats::real_virtuality::paa::Paa;

use crate::error::guarded;
use crate::{GameFiles, GamePath, TerrainError};

/// The kind that stores grey and alpha.
const GREY: u16 = 0x8080;
/// The kinds that can be read; the others exist but the game's icons do not use them.
const READ: [u16; 5] = [0xff01, 0xff05, FOUR_BITS, 0x1555, GREY];
/// At most how many pixels a stored byte stands for: packing makes at most 255 bytes of one,
/// and the densest kind has two pixels in a byte.
const PIXELS_PER_BYTE: u64 = 512;
/// The most pixels a picture may have; the game's largest have a quarter of it.
const MAX_PIXELS: u64 = 8192 * 8192;
/// A kind stored like grey, two packed bytes for each pixel.
const FOUR_BITS: u16 = 0x4444;

/// A picture in colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Picture {
    /// Reads a PAA, of which only the largest picture.
    ///
    /// # Errors
    ///
    /// [`TerrainError::Unreadable`] when it is damaged or of a kind that is not read, which
    /// the error names.
    pub fn parse(bytes: &[u8]) -> Result<Self, TerrainError> {
        picture("picture", bytes)
    }

    /// Reads the picture at `path` of the game.
    ///
    /// # Errors
    ///
    /// [`TerrainError::Missing`] when no PBO holds it, else as for [`Picture::parse`] and
    /// [`GameFiles::read`].
    pub fn read(files: &GameFiles, path: &GamePath) -> Result<Self, TerrainError> {
        picture(path.as_str(), &files.need(path)?)
    }

    /// Pixels in a row.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Rows of pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Red, green, blue and alpha of each pixel, row by row from the top.
    #[must_use]
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

fn picture(name: &str, bytes: &[u8]) -> Result<Picture, TerrainError> {
    let unreadable = |why: &str| TerrainError::unreadable(name, why);
    let kind = bytes.first_chunk().map(|b| u16::from_le_bytes(*b));
    let kind = kind.ok_or_else(|| unreadable("it is too short"))?;
    if !READ.contains(&kind) {
        return Err(unreadable(&format!(
            "pictures of kind {} are not read",
            kind_name(kind)
        )));
    }
    // The parser counts the bytes of grey pictures with 16 bits, too few from 256 x 128 pixels
    // on. So they are read as if each pixel had four numbers of four bits.
    let mut bytes = Cow::Borrowed(bytes);
    if kind == GREY {
        bytes.to_mut()[..2].copy_from_slice(&FOUR_BITS.to_le_bytes());
    }
    let read = |pictures: &[u32]| {
        guarded(name, || {
            Paa::from_reader(&mut Cursor::new(&bytes[..]), Some(pictures))
        })
    };
    // No picture has this number, so this reads only their sizes.
    let sizes = read(&[u32::MAX])?;
    let largest = sizes.mipmaps.first();
    let largest = largest.ok_or_else(|| unreadable("it has no picture"))?;
    let (width, height) = (u32::from(largest.width), u32::from(largest.height));
    let pixels = u64::from(width) * u64::from(height);
    let stored = u64::try_from(largest.data_size).unwrap_or(0);
    let stored = stored.min(bytes.len() as u64);
    if pixels == 0 || pixels > stored * PIXELS_PER_BYTE {
        return Err(unreadable("its size does not fit what is stored"));
    }
    if pixels > MAX_PIXELS {
        return Err(unreadable("it is too large"));
    }
    let data = read(&[0])?.mipmaps.swap_remove(0).data;
    let rgba = if kind == GREY {
        // Red and green hold the grey, blue and alpha the alpha, the lower half first. Four bits
        // became eight by repeating them.
        let (pixels, _) = data.as_chunks::<4>();
        let both = |low: u8, high: u8| (low & 0x0f) | (high & 0xf0);
        let grey = |&[r, g, b, a]: &[u8; 4]| (both(r, g), both(b, a));
        let pixels = pixels.iter().map(grey);
        pixels.flat_map(|(g, a)| [g, g, g, a]).collect()
    } else {
        data
    };
    if rgba.len() as u64 != pixels * 4 {
        return Err(unreadable("its size does not fit what is stored"));
    }
    Ok(Picture {
        width,
        height,
        rgba,
    })
}

fn kind_name(kind: u16) -> String {
    match kind {
        0xff02 => "DXT2".into(),
        0xff03 => "DXT3".into(),
        0xff04 => "DXT4".into(),
        0x8888 => "RGBA8888".into(),
        _ => format!("{kind:#06x}"),
    }
}
