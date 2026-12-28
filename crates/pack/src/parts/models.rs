//! The parts `models` and `model_solids`: what stands on the terrain, once per model.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::types::{Float32Type, UInt32Type};
use arrow_array::{ArrayRef, BooleanArray, StringArray, UInt32Array};
use arrow_schema::DataType::{Boolean, Float32, UInt32, Utf8};
use arrow_schema::Field;

use crate::error::PackError;
use crate::table::{
    column, flags, floats, list, list_type, lists, numbers, texts, write, PartId, Table,
};

pub(crate) const MODELS: PartId = PartId {
    name: "models",
    version: 1,
};
pub(crate) const SOLIDS: PartId = PartId {
    name: "model_solids",
    version: 1,
};

/// The names of the columns with a box.
pub(crate) const BOX: [&str; 6] = ["min_x", "min_y", "min_z", "max_x", "max_y", "max_z"];

/// What an object is for a map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectClass {
    /// A tree.
    Tree,
    /// A bush.
    Bush,
    /// A rock.
    Rock,
    /// A wall or fence.
    Wall,
    /// A building.
    Building,
    /// Anything else.
    Other,
}

impl ObjectClass {
    const ALL: [Self; 6] = [
        Self::Tree,
        Self::Bush,
        Self::Rock,
        Self::Wall,
        Self::Building,
        Self::Other,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Bush => "bush",
            Self::Rock => "rock",
            Self::Wall => "wall",
            Self::Building => "building",
            Self::Other => "other",
        }
    }
}

/// A model used on the terrain. Its number is its place in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// The path of the P3D file inside the game.
    pub path: String,
    /// What its objects are for a map.
    pub class: ObjectClass,
    /// The model's own `map` property, empty when it has none.
    pub map: String,
    /// The size of its box in metres: to the right, forward, up.
    pub size: [f32; 3],
}

/// A convex solid piece of a model, which blocks sight. In model space: right, forward, up.
#[derive(Debug, Clone, PartialEq)]
pub struct Solid {
    /// The sides as `a, b, c, d`, with the inside where `a*x + b*y + c*z <= d`.
    pub planes: Vec<[f32; 4]>,
    /// The lowest corner of its box.
    pub min: [f32; 3],
    /// The highest corner of its box.
    pub max: [f32; 3],
    /// Whether it is the leaf of a door, which may stand open.
    pub door: bool,
}

/// Whether the corners are numbers and the right way round.
pub(crate) fn is_box(min: [f32; 3], max: [f32; 3]) -> bool {
    min.iter()
        .zip(&max)
        .all(|(a, b)| a.is_finite() && b.is_finite() && a <= b)
}

/// The columns of a box per row.
pub(crate) fn box_columns(
    boxes: impl Iterator<Item = ([f32; 3], [f32; 3])> + Clone,
) -> impl Iterator<Item = (Field, ArrayRef)> {
    BOX.iter().enumerate().map(move |(i, name)| {
        let side = |(min, max): ([f32; 3], [f32; 3])| if i < 3 { min[i] } else { max[i - 3] };
        floats(name, boxes.clone().map(side))
    })
}

fn check_model(row: usize, model: &Model) -> Result<(), PackError> {
    if is_box([0.0; 3], model.size) {
        Ok(())
    } else {
        Err(MODELS.bad_row(row, "a size that is no number or below 0"))
    }
}

fn check_solid(row: usize, solid: &Solid) -> Result<(), PackError> {
    if solid.planes.is_empty() || !solid.planes.as_flattened().iter().all(|v| v.is_finite()) {
        Err(SOLIDS.bad_row(row, "no planes, or one that is no number"))
    } else if !is_box(solid.min, solid.max) {
        Err(SOLIDS.bad_row(row, "a box that is no number or turned round"))
    } else {
        Ok(())
    }
}

/// Writes the file of the part `models`.
///
/// # Errors
///
/// [`PackError::BadRow`] for a size that is no number, [`PackError::Invalid`] when the file cannot be
/// written.
pub fn write_models(models: &[Model], file: &mut File) -> Result<(), PackError> {
    for (row, model) in models.iter().enumerate() {
        check_model(row, model)?;
    }
    let text = |name, of: fn(&Model) -> &str| {
        let values = StringArray::from_iter_values(models.iter().map(of));
        column(name, Arc::new(values))
    };
    let size = |name, i: usize| floats(name, models.iter().map(move |m| m.size[i]));
    let columns = vec![
        text("path", |m| &m.path),
        text("class", |m| m.class.name()),
        text("map", |m| &m.map),
        size("size_x", 0),
        size("size_y", 1),
        size("size_z", 2),
    ];
    write(file, MODELS, columns, 0..0, Vec::new())
}

/// Reads the file of the part `models`.
///
/// # Errors
///
/// [`PackError::Io`] when the file cannot be opened, [`PackError::Invalid`] when it is no such part,
/// [`PackError::BadRow`] for a class that is not known or a size that is no number.
pub fn read_models(path: &Path) -> Result<Vec<Model>, PackError> {
    let want = [
        ("path", Utf8),
        ("class", Utf8),
        ("map", Utf8),
        ("size_x", Float32),
        ("size_y", Float32),
        ("size_z", Float32),
    ];
    let mut models = Vec::new();
    Table::open(path, MODELS, &want)?.read(None, |first, batch| {
        let (paths, classes, maps) = (texts(batch, 0)?, texts(batch, 1)?, texts(batch, 2)?);
        let mut size = [&[][..]; 3];
        for (i, side) in size.iter_mut().enumerate() {
            *side = numbers::<Float32Type>(batch, 3 + i)?;
        }
        for i in 0..batch.num_rows() {
            let class = ObjectClass::ALL
                .into_iter()
                .find(|c| c.name() == classes.value(i))
                .ok_or_else(|| MODELS.bad_row(first + i, "a class that is not known"))?;
            let model = Model {
                path: paths.value(i).to_owned(),
                class,
                map: maps.value(i).to_owned(),
                size: size.map(|side| side[i]),
            };
            check_model(first + i, &model)?;
            models.push(model);
        }
        Ok(())
    })?;
    Ok(models)
}

/// Writes the file of the part `model_solids` from the pieces of each model, by the model's number.
///
/// # Errors
///
/// [`PackError::BadRow`] for a piece without planes or with one that is no number,
/// [`PackError::Invalid`] when the file cannot be written.
pub fn write_solids(solids: &[Vec<Solid>], file: &mut File) -> Result<(), PackError> {
    let rows = || solids.iter().flatten();
    for (row, solid) in rows().enumerate() {
        check_solid(row, solid)?;
    }
    let models = (0_u32..)
        .zip(solids)
        .flat_map(|(model, pieces)| pieces.iter().map(move |_| model));
    let doors: BooleanArray = rows().map(|s| Some(s.door)).collect();
    let mut columns = vec![
        column("model", Arc::new(UInt32Array::from_iter_values(models))),
        column("door", Arc::new(doors)),
    ];
    columns.extend(box_columns(rows().map(|s| (s.min, s.max))));
    columns.push(column(
        "planes",
        list::<Float32Type>(rows().map(|s| s.planes.as_flattened())),
    ));
    let starts = solids.iter().scan(0, |at, pieces| {
        let start = *at;
        *at += pieces.len();
        Some(start)
    });
    write(file, SOLIDS, columns, starts, Vec::new())
}

/// Reads the file of the part `model_solids`: the pieces of each of the `models` models.
///
/// # Errors
///
/// [`PackError::Io`] when the file cannot be opened, [`PackError::Invalid`] when it is no such part,
/// [`PackError::BadRow`] for a piece of a model there is not, without planes, or with a number that is
/// none.
pub fn read_solids(path: &Path, models: usize) -> Result<Vec<Vec<Solid>>, PackError> {
    let mut want = vec![("model", UInt32), ("door", Boolean)];
    want.extend(BOX.map(|name| (name, Float32)));
    want.push(("planes", list_type::<Float32Type>()));
    let mut solids = vec![Vec::new(); models];
    Table::open(path, SOLIDS, &want)?.read(None, |first, batch| {
        let (of, doors) = (numbers::<UInt32Type>(batch, 0)?, flags(batch, 1)?);
        let mut sides = [&[][..]; 6];
        for (i, side) in sides.iter_mut().enumerate() {
            *side = numbers::<Float32Type>(batch, 2 + i)?;
        }
        for (i, planes) in lists::<Float32Type>(batch, 8)?.enumerate() {
            let row = first + i;
            let (planes, rest) = planes.as_chunks::<4>();
            if !rest.is_empty() {
                return Err(SOLIDS.bad_row(row, "a plane without 4 numbers"));
            }
            let [x0, y0, z0, x1, y1, z1] = sides.map(|side| side[i]);
            let solid = Solid {
                planes: planes.to_vec(),
                min: [x0, y0, z0],
                max: [x1, y1, z1],
                door: doors.value(i),
            };
            check_solid(row, &solid)?;
            solids
                .get_mut(of[i] as usize)
                .ok_or_else(|| SOLIDS.bad_row(row, format!("there is no model {}", of[i])))?
                .push(solid);
        }
        Ok(())
    })?;
    Ok(solids)
}
