//! ESRI shapefiles with lines, and the dBase table beside them.

use std::ops::Range;

const MAGIC: i32 = 9994;
const HEADER_LEN: usize = 100;
/// Lines, lines with heights and lines with measures. What follows the x and y is not read.
const LINES: [i32; 3] = [3, 13, 23];

/// The x and y of one line.
pub type Part = Vec<[f64; 2]>;

/// The lines of each record, in the order of the table's rows.
pub fn lines(bytes: &[u8]) -> Result<Vec<Vec<Part>>, &'static str> {
    if take(bytes, 0).map(i32::from_be_bytes) != Some(MAGIC) {
        return Err("it is no shapefile");
    }
    if !LINES.contains(&int(bytes, 32).unwrap_or_default()) {
        return Err("its shapes are no lines");
    }
    let mut records = Vec::new();
    let mut rest = bytes.get(HEADER_LEN..).unwrap_or_default();
    while !rest.is_empty() {
        let (record, after) = split_record(rest).ok_or("it is cut short")?;
        records.push(parts(record).ok_or("a record is damaged")?);
        rest = after;
    }
    Ok(records)
}

/// The content of the first record and what comes after it.
fn split_record(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    // Its length is in words of two bytes.
    let words = usize::try_from(i32::from_be_bytes(take(bytes, 4)?)).ok()?;
    bytes.get(8..)?.split_at_checked(words.checked_mul(2)?)
}

fn parts(record: &[u8]) -> Option<Vec<Part>> {
    match int(record, 0)? {
        0 => return Some(Vec::new()),
        kind if LINES.contains(&kind) => {}
        _ => return None,
    }
    let parts = count(record, 36)?;
    let points = count(record, 40)?;
    let (starts, rest) = record.get(44..)?.split_at_checked(parts.checked_mul(4)?)?;
    let points = rest.get(..points.checked_mul(16)?)?.as_chunks::<16>().0;
    let mut starts: Vec<usize> = (0..parts)
        .map(|k| count(starts, k * 4))
        .collect::<Option<_>>()?;
    starts.push(points.len());
    starts
        .windows(2)
        .map(|ends| match *ends {
            [from, to] => points.get(from..to)?.iter().map(point).collect(),
            _ => None,
        })
        .collect()
}

fn point(bytes: &[u8; 16]) -> Option<[f64; 2]> {
    Some([
        f64::from_le_bytes(take(bytes, 0)?),
        f64::from_le_bytes(take(bytes, 8)?),
    ])
}

/// The values of a column of a dBase table, `None` for deleted rows.
pub type Column = Vec<Option<String>>;

/// Reads a column, named in any case; `None` when the table has no such column.
pub fn column(bytes: &[u8], name: &str) -> Result<Option<Column>, &'static str> {
    const CUT: &str = "it is cut short";
    let table = Table::parse(bytes, name).ok_or(CUT)?;
    let Some(cell) = table.cell else {
        return Ok(None);
    };
    let mut column = Vec::new();
    for row in table.rows.chunks_exact(table.row_len) {
        let value = row.get(cell.clone()).ok_or(CUT)?;
        let deleted = row.first() == Some(&b'*');
        column.push((!deleted).then(|| String::from_utf8_lossy(value).trim().to_owned()));
    }
    Ok(Some(column))
}

struct Table<'a> {
    rows: &'a [u8],
    /// Never 0.
    row_len: usize,
    /// Where a row holds the column looked for.
    cell: Option<Range<usize>>,
}

impl<'a> Table<'a> {
    fn parse(bytes: &'a [u8], name: &str) -> Option<Self> {
        let rows = usize::try_from(u32::from_le_bytes(take(bytes, 4)?)).ok()?;
        let header_len = usize::from(u16::from_le_bytes(take(bytes, 8)?));
        let row_len = usize::from(u16::from_le_bytes(take(bytes, 10)?));
        // A row starts with the mark of a deleted one.
        let mut from = 1;
        let mut cell = None;
        let mut fields = bytes.get(32..)?;
        while *fields.first()? != 0x0d {
            let (field, rest) = fields.split_at_checked(32)?;
            let len = usize::from(*field.get(16)?);
            let title = field.get(..11)?.split(|&b| b == 0).next()?;
            if cell.is_none() && title.trim_ascii().eq_ignore_ascii_case(name.as_bytes()) {
                cell = Some(from..from + len);
            }
            from += len;
            fields = rest;
        }
        let rows = bytes.get(header_len..)?.get(..rows.checked_mul(row_len)?)?;
        (row_len > 0).then_some(Self {
            rows,
            row_len,
            cell,
        })
    }
}

fn take<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk().copied()
}

fn int(bytes: &[u8], at: usize) -> Option<i32> {
    take(bytes, at).map(i32::from_le_bytes)
}

fn count(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(int(bytes, at)?).ok()
}
