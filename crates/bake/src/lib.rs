//! Bakes an installed terrain into a map pack.
//!
//! [`bake`] builds the shared parts that are absent, outdated, or were made without files that
//! are there now, and leaves all others as they are.

mod error;
mod facts;
mod needs;
mod parts;
mod request;
mod run;
mod shape;

pub use error::BakeError;
pub use request::{ModelSource, Report, Request, Step, PARTS};
pub use run::bake;
