//! The rows of each part.

mod buildings;
mod forest;
mod ground;
pub mod icons;
mod objects;
mod places;
mod rocks;
mod runway;
mod walls;

use std::fs::File;

use arma_terrain_pack::{Extender, FlatPart, PackError, Rock, SharedPart};

use crate::facts::Facts;
use crate::BakeError;

/// Writes the rows of a part into its file.
type Write<'a> = Box<dyn FnOnce(&mut File) -> Result<(), PackError> + 'a>;

/// A part ready to be written.
pub struct Built<'a> {
    pub write: Write<'a>,
    /// How many rows were left out because their shape or a number is none.
    pub left_out: usize,
    /// The files that are there and could not be read, and why.
    pub unreadable: Vec<(String, String)>,
}

impl<'a> Built<'a> {
    fn new(write: impl FnOnce(&mut File) -> Result<(), PackError> + 'a) -> Self {
        Self {
            write: Box::new(write),
            left_out: 0,
            unreadable: Vec::new(),
        }
    }

    /// The rows of a flat part, without those the pack would refuse.
    fn flat<T: FlatPart + 'a>(mut rows: Vec<T>) -> Self {
        let all = rows.len();
        rows.retain(|row| row.fault().is_none());
        let left_out = all - rows.len();
        Self {
            left_out,
            ..Self::new(move |file| T::write(&rows, file))
        }
    }
}

/// Works out the rows of `part`. The parts it is made from are in the pack.
pub fn build<'a>(
    part: SharedPart,
    facts: &'a Facts<'_>,
    pack: &Extender,
) -> Result<Built<'a>, BakeError> {
    match part {
        SharedPart::Heights => ground::heights(facts),
        SharedPart::Models => objects::models(facts),
        SharedPart::ModelSolids => objects::solids(facts),
        SharedPart::Objects => objects::objects(facts),
        SharedPart::Buildings => buildings::buildings(facts),
        SharedPart::Roads => ground::roads(facts),
        SharedPart::Forest => Ok(forest::forest(facts)),
        SharedPart::Water => Ok(ground::water(facts)),
        SharedPart::Places => places::places(facts),
        SharedPart::Walls => walls::walls(facts),
        SharedPart::Icons => icons::icons(facts),
        SharedPart::Rocks => rocks::rocks(facts),
        SharedPart::RockAreas => {
            let rocks = Rock::read(&pack.part(&SharedPart::Rocks.key())?)?;
            Ok(rocks::areas(&rocks))
        }
    }
}
