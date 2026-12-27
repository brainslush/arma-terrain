//! The part `icons`: the pictures of the game's map icons.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::{BinaryArray, StringArray};
use arrow_schema::DataType::{Binary, Utf8};

use crate::error::PackError;
use crate::table::{binaries, column, texts, write, PartId, Table};

pub(crate) const PART: PartId = PartId {
    name: "icons",
    version: 1,
};

/// A map icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    /// Its name, as the `detail` of a place says it.
    pub name: String,
    /// The PNG file.
    pub png: Vec<u8>,
}

/// Writes the file of the part `icons`.
///
/// # Errors
///
/// [`PackError::Invalid`] when the file cannot be written.
pub fn write_icons(icons: &[Icon], file: &mut File) -> Result<(), PackError> {
    let names = StringArray::from_iter_values(icons.iter().map(|i| &i.name));
    let pictures = BinaryArray::from_iter_values(icons.iter().map(|i| &i.png));
    let columns = vec![
        column("name", Arc::new(names)),
        column("png", Arc::new(pictures)),
    ];
    write(file, PART, columns, 0..0, Vec::new())
}

/// Reads the file of the part `icons`.
///
/// # Errors
///
/// [`PackError::Io`] when the file cannot be opened, [`PackError::Invalid`] when it is no such part.
pub fn read_icons(path: &Path) -> Result<Vec<Icon>, PackError> {
    let mut icons = Vec::new();
    Table::open(path, PART, &[("name", Utf8), ("png", Binary)])?.read(None, |_, batch| {
        let (names, pictures) = (texts(batch, 0)?, binaries(batch, 1)?);
        icons.extend((0..batch.num_rows()).map(|i| Icon {
            name: names.value(i).to_owned(),
            png: pictures.value(i).to_vec(),
        }));
        Ok(())
    })?;
    Ok(icons)
}
