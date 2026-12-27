//! Tests on made-up game files, through the public API.
#![expect(clippy::unwrap_used, reason = "the builders are test code too")]

mod building;
mod common;
mod config;
mod config_facts;
mod files;
mod model;
mod picture;
mod roads;
mod solid;
mod surface;
mod world;
