use std::fs;
use std::path::Path;

/// A plain PBO: the `prefix` property, the files, and an empty checksum.
pub fn pbo(prefix: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = vec![0];
    out.extend_from_slice(b"sreV");
    out.extend_from_slice(&[0; 16]);
    out.extend_from_slice(b"prefix\0");
    out.extend_from_slice(prefix.as_bytes());
    out.extend_from_slice(b"\0\0");
    for (name, data) in files {
        let size = u32::try_from(data.len()).unwrap().to_le_bytes();
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&[0; 5]);
        out.extend_from_slice(&size);
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&size);
    }
    out.extend_from_slice(&[0; 21]);
    for (_, data) in files {
        out.extend_from_slice(data);
    }
    out.extend_from_slice(&[0; 21]);
    out
}

/// Writes a PBO to `folder/name`.
pub fn put(folder: &Path, name: &str, prefix: &str, files: &[(&str, &[u8])]) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, pbo(prefix, files)).unwrap();
}
