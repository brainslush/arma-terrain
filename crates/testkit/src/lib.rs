//! Builders of made-up game files, for the tests of the other crates only.

#![expect(
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    clippy::unwrap_used,
    reason = "test code: it fails by panicking"
)]

pub mod oprw;
pub mod pbo;
pub mod rap;
pub mod shape;
