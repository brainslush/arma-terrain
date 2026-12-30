//! The part `objects`: everything placed on the terrain.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::types::{Float32Type, UInt32Type};
use arrow_array::{BooleanArray, RecordBatch, UInt32Array};
use arrow_schema::DataType::{Boolean, Float32, UInt32};

use crate::error::PackError;
use crate::parts::models::{box_columns, is_box, BOX};
use crate::table::{block_of, block_starts, column, floats, numbers, write, Area, PartId, Table};

pub(crate) const PART: PartId = PartId {
    name: "objects",
    version: 2,
};

/// The columns of the transform: three axis vectors, then the origin.
const TRANSFORM: [&str; 12] = [
    "xx", "xy", "xz", "yx", "yy", "yz", "zx", "zy", "zz", "x", "y", "z",
];

/// Where and how a model stands in the world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// Where one metre to the model's right leads, in world directions, scale included.
    pub x: [f32; 3],
    /// Where one metre forward leads.
    pub y: [f32; 3],
    /// Where one metre up leads.
    pub z: [f32; 3],
    /// Where the model's origin stands: east, north, height over the sea.
    pub origin: [f32; 3],
}

impl Transform {
    /// Takes a point of the model to its place in the world.
    #[must_use]
    pub fn apply(&self, point: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|i| {
            self.x[i] * point[0] + self.y[i] * point[1] + self.z[i] * point[2] + self.origin[i]
        })
    }

    fn values(&self) -> [f32; 12] {
        let vectors = [self.x, self.y, self.z, self.origin];
        std::array::from_fn(|i| vectors[i / 3][i % 3])
    }

    fn of(values: [f32; 12]) -> Self {
        let vector = |from: usize| std::array::from_fn(|i| values[from + i]);
        Self {
            x: vector(0),
            y: vector(3),
            z: vector(6),
            origin: vector(9),
        }
    }
}

/// One placed object.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    /// The game's own number of it, as the world file gives it: the same as long as the terrain's
    /// version is, and not checked for doubles. Other parts name an object by its place in
    /// [`Objects`] instead.
    pub id: u32,
    /// The number of its model.
    pub model: u32,
    /// Where and how it stands.
    pub transform: Transform,
    /// The lowest corner of the world box of its solid pieces, or of its model's box without any.
    pub min: [f32; 3],
    /// The highest corner of that box.
    pub max: [f32; 3],
}

impl Object {
    /// Whether all of it is below the sea.
    #[must_use]
    pub fn under_water(&self) -> bool {
        self.max[2] < 0.0
    }

    fn block(&self) -> (i32, i32) {
        block_of(self.transform.origin[0], self.transform.origin[1])
    }

    fn check(&self, row: usize, models: usize) -> Result<(), PackError> {
        if self.model as usize >= models {
            Err(PART.bad_row(row, format!("there is no model {}", self.model)))
        } else if !self.transform.values().iter().all(|v| v.is_finite()) {
            Err(PART.bad_row(row, "a position that is no number"))
        } else if !is_box(self.min, self.max) {
            Err(PART.bad_row(row, "a box that is no number or turned round"))
        } else {
            Ok(())
        }
    }
}

/// All objects of a terrain. An object's number is its place in this list.
#[derive(Debug, Clone, PartialEq)]
pub struct Objects(Vec<Object>);

impl Objects {
    /// Takes the objects in any order and gives them their numbers, area by area.
    ///
    /// # Errors
    ///
    /// [`PackError::BadRow`], with the place in the given list, for an object of a model there is not
    /// among `models`, or with a number that is none.
    pub fn new(mut objects: Vec<Object>, models: usize) -> Result<Self, PackError> {
        for (row, object) in objects.iter().enumerate() {
            object.check(row, models)?;
        }
        // Stable, so the same terrain always gives the same numbers.
        objects.sort_by_key(Object::block);
        Ok(Self(objects))
    }

    /// The objects by number.
    #[must_use]
    pub fn as_slice(&self) -> &[Object] {
        &self.0
    }

    /// Writes the part's file.
    ///
    /// # Errors
    ///
    /// [`PackError::Invalid`] when the file cannot be written.
    pub fn write(&self, file: &mut File) -> Result<(), PackError> {
        let rows = || self.0.iter();
        let ids = UInt32Array::from_iter_values(rows().map(|o| o.id));
        let models = UInt32Array::from_iter_values(rows().map(|o| o.model));
        let mut columns = vec![
            column("id", Arc::new(ids)),
            column("model", Arc::new(models)),
        ];
        for (i, name) in TRANSFORM.iter().enumerate() {
            columns.push(floats(name, rows().map(|o| o.transform.values()[i])));
        }
        columns.extend(box_columns(rows().map(|o| (o.min, o.max))));
        let under: BooleanArray = rows().map(|o| Some(o.under_water())).collect();
        columns.push(column("under_water", Arc::new(under)));
        let starts = block_starts(rows().map(Object::block));
        write(file, PART, columns, starts, Vec::new())
    }

    /// Reads all objects.
    ///
    /// # Errors
    ///
    /// [`PackError::Io`] when the file cannot be opened, [`PackError::Invalid`] when it is no such part,
    /// [`PackError::BadRow`] as in [`Objects::new`].
    pub fn read(path: &Path, models: usize) -> Result<Self, PackError> {
        let table = open(path)?;
        // Room for all at once, but no more than a large terrain needs: the file may be lying.
        let mut objects = Vec::with_capacity(table.rows().min(1 << 22));
        table.read(None, |first, batch| {
            each(batch, first, models, |_, object| objects.push(object))
        })?;
        Ok(Self(objects))
    }

    /// Reads the objects whose box touches `area`, each with its number.
    ///
    /// # Errors
    ///
    /// As [`Objects::read`].
    pub fn read_area(
        path: &Path,
        models: usize,
        area: &Area,
    ) -> Result<Vec<(u32, Object)>, PackError> {
        let table = open(path)?;
        let groups = table.groups_touching(["min_x", "min_y", "max_x", "max_y"], area);
        let mut found = Vec::new();
        table.read(Some(groups), |first, batch| {
            each(batch, first, models, |number, object| {
                if area.touches([object.min[0], object.min[1], object.max[0], object.max[1]]) {
                    found.push((number, object));
                }
            })
        })?;
        Ok(found)
    }
}

fn open(path: &Path) -> Result<Table, PackError> {
    let mut want = vec![("id", UInt32), ("model", UInt32)];
    want.extend(TRANSFORM.map(|name| (name, Float32)));
    want.extend(BOX.map(|name| (name, Float32)));
    want.push(("under_water", Boolean));
    Table::open(path, PART, &want)
}

/// Gives `take` each object of a batch with its number.
fn each(
    batch: &RecordBatch,
    first: usize,
    models: usize,
    mut take: impl FnMut(u32, Object),
) -> Result<(), PackError> {
    let id = numbers::<UInt32Type>(batch, 0)?;
    let model = numbers::<UInt32Type>(batch, 1)?;
    let mut values = [&[][..]; 18];
    for (i, column) in values.iter_mut().enumerate() {
        *column = numbers::<Float32Type>(batch, 2 + i)?;
    }
    for (i, (id, model)) in id.iter().zip(model).enumerate() {
        let row = first + i;
        let at = |column: usize| values[column][i];
        let object = Object {
            id: *id,
            model: *model,
            transform: Transform::of(std::array::from_fn(at)),
            min: std::array::from_fn(|side| at(12 + side)),
            max: std::array::from_fn(|side| at(15 + side)),
        };
        object.check(row, models)?;
        let number = u32::try_from(row).map_err(|e| PART.bad_row(row, e.to_string()))?;
        take(number, object);
    }
    Ok(())
}
