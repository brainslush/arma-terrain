//! The Parquet files behind the parts: row groups that end at area blocks, and area reads.

use std::fs::File;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::{
    Array, ArrayRef, ArrowPrimitiveType, BinaryArray, BooleanArray, Float32Array, ListArray,
    PrimitiveArray, RecordBatch, StringArray,
};
use arrow_buffer::OffsetBuffer;
use arrow_schema::{ArrowError, DataType, Field, Schema};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::{ArrowSchemaConverter, ArrowWriter};
use parquet::basic::{Compression, Encoding, Type, ZstdLevel};
use parquet::errors::ParquetError;
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;
use parquet::file::statistics::Statistics;

use crate::error::PackError;

/// The side of the square area blocks rows are ordered by, in metres.
pub(crate) const BLOCK_M: f32 = 512.0;

/// The rows after which a row group ends at the next block border.
const GROUP_ROWS: usize = 16_384;

/// The most rows read at once.
const BATCH_ROWS: usize = 65_536;

/// The metadata key naming the part a file holds.
const PART: &str = "arma_terrain_part";

/// A box on the map, in world metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub(crate) x0: f32,
    pub(crate) y0: f32,
    pub(crate) x1: f32,
    pub(crate) y1: f32,
}

impl Area {
    /// Takes the west, south, east and north border.
    ///
    /// # Errors
    ///
    /// [`PackError::Invalid`] unless they are numbers with west <= east and south <= north.
    pub fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Result<Self, PackError> {
        if [x0, y0, x1, y1].iter().all(|v| v.is_finite()) && x0 <= x1 && y0 <= y1 {
            Ok(Self { x0, y0, x1, y1 })
        } else {
            Err(PackError::invalid(
                format!("area {x0}, {y0} to {x1}, {y1}"),
                "numbers, west to east and south to north",
            ))
        }
    }
}

impl Area {
    /// Whether a box, given as west, south, east and north side, touches the area.
    pub(crate) fn touches(&self, [west, south, east, north]: [f32; 4]) -> bool {
        west <= self.x1 && east >= self.x0 && south <= self.y1 && north >= self.y0
    }
}

/// The area block a point lies in, ordered row by row from the south-west.
pub(crate) fn block_of(x: f32, y: f32) -> (i32, i32) {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a cast keeps to the range of i32, and terrains are far smaller"
    )]
    let index = |v: f32| (v / BLOCK_M).floor() as i32;
    (index(y), index(x))
}

/// The rows at which a new block starts.
pub(crate) fn block_starts(
    blocks: impl Iterator<Item = (i32, i32)>,
) -> impl Iterator<Item = usize> {
    let mut last = None;
    blocks
        .enumerate()
        .filter_map(move |(row, block)| (last.replace(block) != Some(block)).then_some(row))
}

/// A part's name and version as its file states them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PartId {
    pub(crate) name: &'static str,
    pub(crate) version: u32,
}

impl PartId {
    fn label(self) -> String {
        format!("{} {}", self.name, self.version)
    }

    /// The error that a row of the part breaks a rule.
    pub(crate) fn bad_row(self, row: usize, why: impl Into<String>) -> PackError {
        PackError::BadRow {
            part: self.name,
            row,
            why: why.into(),
        }
    }

    fn cannot_write(self, why: &impl ToString) -> PackError {
        PackError::invalid(self.name, why.to_string())
    }
}

/// A column without empty values.
pub(crate) fn column(name: &str, values: ArrayRef) -> (Field, ArrayRef) {
    (Field::new(name, values.data_type().clone(), false), values)
}

/// A column of 32-bit floats.
pub(crate) fn floats(name: &str, values: impl Iterator<Item = f32>) -> (Field, ArrayRef) {
    column(name, Arc::new(Float32Array::from_iter_values(values)))
}

/// The type of a column with a list of numbers per row.
pub(crate) fn list_type<T: ArrowPrimitiveType>() -> DataType {
    DataType::List(list_item::<T>())
}

fn list_item<T: ArrowPrimitiveType>() -> Arc<Field> {
    Arc::new(Field::new("item", T::DATA_TYPE, false))
}

/// The values of a column with a list of numbers per row.
pub(crate) fn list<'a, T: ArrowPrimitiveType>(
    rows: impl Iterator<Item = &'a [T::Native]> + Clone,
) -> ArrayRef {
    let ends = OffsetBuffer::from_lengths(rows.clone().map(<[T::Native]>::len));
    let values = PrimitiveArray::<T>::from_iter_values(rows.flatten().copied());
    let values = Arc::new(values);
    Arc::new(ListArray::new(list_item::<T>(), ends, values, None))
}

/// Writes a part's file. `blocks` are the rows at which an area block starts, rising.
pub(crate) fn write(
    file: &mut File,
    part: PartId,
    columns: Vec<(Field, ArrayRef)>,
    blocks: impl Iterator<Item = usize>,
    metadata: Vec<(String, String)>,
) -> Result<(), PackError> {
    let fails = |e: ParquetError| part.cannot_write(&e);
    let (fields, arrays): (Vec<Field>, Vec<ArrayRef>) = columns.into_iter().unzip();
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(Arc::clone(&schema), arrays)
        .map_err(|e: ArrowError| part.cannot_write(&e))?;

    let mut properties = WriterProperties::builder()
        .set_compression(Compression::ZSTD(ZstdLevel::try_new(3).map_err(fails)?))
        .set_max_row_group_row_count(None);
    let leaves = ArrowSchemaConverter::new()
        .convert(&schema)
        .map_err(fails)?;
    for leaf in leaves.columns() {
        if matches!(leaf.physical_type(), Type::FLOAT | Type::DOUBLE) {
            // Close positions share their high bytes: split by byte they pack best.
            properties = properties
                .set_column_dictionary_enabled(leaf.path().clone(), false)
                .set_column_encoding(leaf.path().clone(), Encoding::BYTE_STREAM_SPLIT);
        }
    }
    let mut writer = ArrowWriter::try_new(file, schema, Some(properties.build())).map_err(fails)?;
    writer.append_key_value_metadata(KeyValue::new(PART.to_owned(), part.label()));
    for (key, value) in metadata {
        writer.append_key_value_metadata(KeyValue::new(key, value));
    }
    for group in groups(blocks, batch.num_rows()) {
        writer
            .write(&batch.slice(group.start, group.len()))
            .and_then(|()| writer.flush())
            .map_err(fails)?;
    }
    writer.close().map_err(fails)?;
    Ok(())
}

/// The row groups of `rows` rows: whole blocks until there are [`GROUP_ROWS`].
fn groups(blocks: impl Iterator<Item = usize>, rows: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for border in blocks {
        if border - start >= GROUP_ROWS {
            out.push(start..border);
            start = border;
        }
    }
    if start < rows {
        out.push(start..rows);
    }
    out
}

/// Whether two types hold the same values. Other writers name list items differently, and mark
/// columns that may be empty although nothing in them is.
fn is_same(held: &DataType, want: &DataType) -> bool {
    match (held, want) {
        (DataType::List(a), DataType::List(b)) => is_same(a.data_type(), b.data_type()),
        (DataType::Struct(a), DataType::Struct(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(a, b)| a.name() == b.name() && is_same(a.data_type(), b.data_type()))
        }
        _ => held == want,
    }
}

/// Whether a value in the column, or inside one of its values, is empty.
fn has_gaps(array: &dyn Array) -> bool {
    array.null_count() > 0
        || array
            .as_list_opt::<i32>()
            .is_some_and(|l| has_gaps(&**l.values()))
        || array
            .as_struct_opt()
            .is_some_and(|s| s.columns().iter().any(|c| has_gaps(&**c)))
}

/// A part's file opened for reading.
pub(crate) struct Table {
    path: PathBuf,
    builder: ParquetRecordBatchReaderBuilder<File>,
    /// The rows of each row group.
    groups: Vec<Range<usize>>,
}

impl Table {
    /// Opens the file of `part`, which must have the columns `want` first and in this order.
    pub(crate) fn open(
        path: &Path,
        part: PartId,
        want: &[(&str, DataType)],
    ) -> Result<Self, PackError> {
        let file = File::open(path).map_err(PackError::io(path))?;
        let broken = |why: String| PackError::invalid(path.display().to_string(), why);
        let builder =
            ParquetRecordBatchReaderBuilder::try_new(file).map_err(|e| broken(e.to_string()))?;
        let mut groups = Vec::new();
        let mut start = 0_usize;
        for group in builder.metadata().row_groups() {
            let end = usize::try_from(group.num_rows())
                .ok()
                .and_then(|rows| start.checked_add(rows))
                .ok_or_else(|| broken("row groups of no possible size".into()))?;
            groups.push(start..end);
            start = end;
        }
        let table = Self {
            path: path.to_owned(),
            builder,
            groups,
        };
        let held = table.metadata(PART).unwrap_or("no part");
        if held != part.label() {
            return Err(table.broken(format!("holds {held}, not {}", part.label())));
        }
        let fields = table.builder.schema().fields();
        for (i, (name, kind)) in want.iter().enumerate() {
            let fits = fields
                .get(i)
                .is_some_and(|f| f.name() == name && is_same(f.data_type(), kind));
            if !fits {
                return Err(table.broken(format!("column {i} is not {name} as {kind}")));
            }
        }
        Ok(table)
    }

    /// The error that the file breaks a rule.
    pub(crate) fn broken(&self, why: impl Into<String>) -> PackError {
        PackError::invalid(self.path.display().to_string(), why)
    }

    /// A value of the file's own metadata.
    pub(crate) fn metadata(&self, key: &str) -> Option<&str> {
        let pairs = self
            .builder
            .metadata()
            .file_metadata()
            .key_value_metadata()?;
        pairs.iter().find(|p| p.key == key)?.value.as_deref()
    }

    /// The rows of each row group, as the file states them. It may be lying.
    pub(crate) fn groups(&self) -> &[Range<usize>] {
        &self.groups
    }

    /// The number of rows, as the file states it. It may be lying.
    pub(crate) fn rows(&self) -> usize {
        self.groups.last().map_or(0, |g| g.end)
    }

    /// The row groups that may hold a row whose box touches `area`.
    ///
    /// `sides` are the leaf columns with the west, south, east and north side of the rows' boxes. A
    /// group without statistics is kept.
    pub(crate) fn groups_touching(&self, sides: [&str; 4], area: &Area) -> Vec<usize> {
        let groups = self.builder.metadata().row_groups();
        (0..groups.len())
            .filter(|i| {
                let range = |leaf: &str| {
                    let column = groups[*i]
                        .columns()
                        .iter()
                        .find(|c| c.column_path().string() == leaf)?;
                    match column.statistics()? {
                        Statistics::Float(s) => Some((*s.min_opt()?, *s.max_opt()?)),
                        _ => None,
                    }
                };
                let [west, south, east, north] = sides.map(range);
                west.is_none_or(|(min, _)| min <= area.x1)
                    && south.is_none_or(|(min, _)| min <= area.y1)
                    && east.is_none_or(|(_, max)| max >= area.x0)
                    && north.is_none_or(|(_, max)| max >= area.y0)
            })
            .collect()
    }

    /// Reads the row groups `only`, or all, giving `take` each batch with the number of its first row.
    pub(crate) fn read(
        self,
        only: Option<Vec<usize>>,
        mut take: impl FnMut(usize, &RecordBatch) -> Result<(), PackError>,
    ) -> Result<(), PackError> {
        let Self {
            path,
            builder,
            groups,
        } = self;
        let broken = |e: String| PackError::invalid(path.display().to_string(), e);
        let picked = only.unwrap_or_else(|| (0..groups.len()).collect());
        // The numbers of the rows that will come, group by group.
        let mut coming = picked.iter().filter_map(|g| groups.get(*g).cloned());
        let mut now = coming.next().unwrap_or(0..0);
        let reader = builder
            .with_row_groups(picked.clone())
            .with_batch_size(BATCH_ROWS)
            .build()
            .map_err(|e| broken(e.to_string()))?;
        for batch in reader {
            let batch = batch.map_err(|e| broken(e.to_string()))?;
            if batch.columns().iter().any(|c| has_gaps(&**c)) {
                return Err(broken("a column with empty values".into()));
            }
            // A batch may span groups, whose row numbers need not follow each other.
            let mut at = 0;
            while at < batch.num_rows() {
                if now.is_empty() {
                    now = coming
                        .next()
                        .ok_or_else(|| broken("more rows than its groups say".into()))?;
                    continue;
                }
                let n = now.len().min(batch.num_rows() - at);
                take(now.start, &batch.slice(at, n))?;
                now.start += n;
                at += n;
            }
        }
        if now.is_empty() && coming.all(|g| g.is_empty()) {
            Ok(())
        } else {
            Err(broken("fewer rows than its groups say".into()))
        }
    }
}

/// The numbers of a column.
pub(crate) fn numbers<T: ArrowPrimitiveType>(
    batch: &RecordBatch,
    column: usize,
) -> Result<&[T::Native], PackError> {
    let array = batch.column(column).as_primitive_opt::<T>();
    array.map(|a| &**a.values()).ok_or_else(|| mistyped(column))
}

/// The yes and no of a column.
pub(crate) fn flags(batch: &RecordBatch, column: usize) -> Result<&BooleanArray, PackError> {
    let array = batch.column(column).as_boolean_opt();
    array.ok_or_else(|| mistyped(column))
}

/// The texts of a column.
pub(crate) fn texts(batch: &RecordBatch, column: usize) -> Result<&StringArray, PackError> {
    let array = batch.column(column).as_string_opt();
    array.ok_or_else(|| mistyped(column))
}

/// The byte strings of a column.
pub(crate) fn binaries(batch: &RecordBatch, column: usize) -> Result<&BinaryArray, PackError> {
    let array = batch.column(column).as_binary_opt();
    array.ok_or_else(|| mistyped(column))
}

/// The number lists of a column, one item per row.
pub(crate) fn lists<T: ArrowPrimitiveType>(
    batch: &RecordBatch,
    column: usize,
) -> Result<impl Iterator<Item = &[T::Native]>, PackError> {
    let lists = batch
        .column(column)
        .as_list_opt::<i32>()
        .ok_or_else(|| mistyped(column))?;
    let values = lists
        .values()
        .as_primitive_opt::<T>()
        .ok_or_else(|| mistyped(column))?
        .values();
    let ends = lists.value_offsets().windows(2);
    Ok(ends.map(|w| {
        let at = |i: i32| usize::try_from(i).unwrap_or(0);
        &values[at(w[0])..at(w[1])]
    }))
}

/// [`Table::open`] checks the types, so this names a mistake in this crate.
fn mistyped(column: usize) -> PackError {
    PackError::invalid(format!("column {column}"), "read as another type")
}
