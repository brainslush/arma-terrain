/// A `.shp` with one record per road; a road is a list of parts. An empty one is a null shape.
pub fn shp(roads: &[&[&[[f64; 2]]]]) -> Vec<u8> {
    let mut out = 9994_i32.to_be_bytes().to_vec();
    out.resize(32, 0);
    out.extend(3_i32.to_le_bytes());
    out.resize(100, 0);
    for parts in roads {
        let mut record = Vec::new();
        if parts.is_empty() {
            record.extend(0_i32.to_le_bytes());
        } else {
            record.extend(3_i32.to_le_bytes());
            record.resize(36, 0);
            record.extend(int(parts.len()));
            record.extend(int(parts.iter().map(|p| p.len()).sum()));
            let mut start = 0;
            for part in *parts {
                record.extend(int(start));
                start += part.len();
            }
            for n in parts.iter().copied().flatten().flatten() {
                record.extend(n.to_le_bytes());
            }
        }
        out.extend([0, 0, 0, 1]);
        out.extend(i32::try_from(record.len() / 2).unwrap().to_be_bytes());
        out.extend(record);
    }
    out
}

fn int(n: usize) -> [u8; 4] {
    i32::try_from(n).unwrap().to_le_bytes()
}

/// A `.dbf` with a column `NAME` and a column `ID`; a row without an id is deleted.
pub fn dbf(ids: &[Option<&str>]) -> Vec<u8> {
    let mut out = vec![3, 26, 1, 1];
    out.extend(int(ids.len()));
    out.extend([97, 0, 11, 0]);
    out.resize(32, 0);
    for (name, len) in [("NAME", 6), ("ID", 4)] {
        let mut field = [0; 32];
        field[..name.len()].copy_from_slice(name.as_bytes());
        field[16] = len;
        out.extend(field);
    }
    out.push(0x0d);
    for id in ids {
        out.push(if id.is_some() { b' ' } else { b'*' });
        out.extend(format!("road  {:>4}", id.unwrap_or("1")).bytes());
    }
    out
}
