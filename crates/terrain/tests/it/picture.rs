use std::io::Cursor;

use arma_file_formats::real_virtuality::paa::Paa;
use arma_terrain::{GameFiles, GamePath, Picture, TerrainError};
use proptest::prelude::*;
use tempfile::tempdir;

use arma_terrain_testkit::pbo::put;

/// A PAA of this kind with one picture.
fn paa(kind: u16, [width, height]: [u16; 2], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for number in [kind, 0, width, height] {
        out.extend_from_slice(&number.to_le_bytes());
    }
    let size = u32::try_from(data.len()).unwrap().to_le_bytes();
    out.extend_from_slice(&size[..3]);
    out.extend_from_slice(data);
    out.extend_from_slice(&[0; 6]);
    out
}

/// Bytes stored as LZSS that repeats nothing.
fn lzss(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for eight in data.chunks(8) {
        out.push(0xff);
        out.extend_from_slice(eight);
    }
    let sum: i32 = data.iter().map(|&b| i32::from(b.cast_signed())).sum();
    out.extend_from_slice(&sum.to_le_bytes());
    out
}

#[test]
fn grey_pictures_become_rgba() {
    let grey = paa(0x8080, [2, 1], &lzss(&[10, 255, 200, 0]));
    let picture = Picture::parse(&grey).unwrap();
    assert_eq!((picture.width(), picture.height()), (2, 1));
    assert_eq!(picture.rgba(), [10, 10, 10, 255, 200, 200, 200, 0]);
    // More bytes than 16 bits can count.
    let large = [0x12, 0xfe].repeat(256 * 256);
    let picture = Picture::parse(&paa(0x8080, [256, 256], &lzss(&large))).unwrap();
    assert_eq!(picture.rgba(), [0x12, 0x12, 0x12, 0xfe].repeat(256 * 256));
}

#[test]
fn the_largest_picture_is_read_through_its_path() {
    let mut bytes = Cursor::new(Vec::new());
    let pixels = [255, 0, 0, 255].repeat(16 * 8);
    Paa::from_image(16, 8, pixels.clone())
        .write(&mut bytes, None)
        .unwrap();
    let dir = tempdir().unwrap();
    put(dir.path(), "a.pbo", "p", &[("red_ca.paa", bytes.get_ref())]);
    let files = GameFiles::open(&[dir.path().to_owned()]).unwrap();
    let read = |path| Picture::read(&files, &GamePath::new(path).unwrap());
    let picture = read(r"p\red_ca.paa").unwrap();
    assert_eq!((picture.width(), picture.height()), (16, 8));
    assert_eq!(picture.rgba(), pixels);
    assert!(matches!(read(r"p\none.paa"), Err(TerrainError::Missing(_))));
}

#[test]
fn an_unsupported_kind_is_named_in_the_error() {
    let error = |bytes: &[u8]| Picture::parse(bytes).unwrap_err().to_string();
    let dxt3 = error(&paa(0xff03, [4, 4], &[0; 16]));
    assert!(dxt3.contains("DXT3"), "{dxt3}");
    let unknown = error(&paa(0x1234, [4, 4], &[0; 16]));
    assert!(unknown.contains("0x1234"), "{unknown}");
}

#[test]
fn a_picture_larger_than_its_file_can_hold_is_refused() {
    for kind in [0xff01, 0xff05, 0x4444, 0x8080] {
        let claims = paa(kind, [0x7fff, 0xffff], &[0; 64]);
        assert!(Picture::parse(&claims).is_err(), "{kind:#x}");
    }
    assert!(Picture::parse(&paa(0xff01, [0, 0], &[])).is_err());
    // Packed well enough, this one would need 4 GB.
    let huge = paa(0xff01, [0xffff, 0x8000], &vec![0; 1 << 22]);
    let error = Picture::parse(&huge).unwrap_err().to_string();
    assert!(error.contains("too large"), "{error}");
}

proptest! {
    #[test]
    fn random_pictures_never_crash(
        kind in proptest::sample::select(vec![0xff01, 0xff05, 0x4444, 0x1555, 0x8080]),
        width: u16,
        height: u16,
        junk in proptest::collection::vec(any::<u8>(), 0..200),
        rest in proptest::collection::vec(any::<u8>(), 0..20),
    ) {
        let _ = Picture::parse(&[paa(kind, [width, height], &junk), rest].concat());
    }
}
