//! The parts with flat shapes, as GeoParquet 1.1.

use std::collections::BTreeSet;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::types::{Float32Type, UInt32Type};
use arrow_array::{
    ArrayRef, BinaryArray, BooleanArray, Float32Array, StringArray, StructArray, UInt32Array,
};
use arrow_schema::{DataType, Field, Fields};

use crate::error::PackError;
use crate::shape::Shape;
use crate::table::{
    binaries, block_of, block_starts, column, flags, list, list_type, lists, numbers, texts, write,
    Area, PartId, Table,
};

/// How the rows of a flat part are stored. Private, so that only this crate defines parts.
mod row {
    use crate::shape::Shape;

    /// A value of a row.
    #[derive(Debug, Clone, PartialEq)]
    pub enum Value {
        Count(u32),
        Number(f32),
        Flag(bool),
        Text(String),
        Counts(Vec<u32>),
    }

    /// The type of a column.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Kind {
        Count,
        Number,
        Flag,
        Text,
        Counts,
    }

    pub trait Row: Sized {
        /// The kinds of shape a row may have.
        const SHAPES: &'static [&'static str];
        /// The columns beside the shape.
        const COLUMNS: &'static [(&'static str, Kind)];
        fn shape(&self) -> &Shape;
        /// The values in the order of the columns.
        fn values(&self) -> Vec<Value>;
        /// The row with these values, or the rule they break.
        fn of(shape: Shape, values: &[Value]) -> Result<Self, &'static str>;
        /// The rule of this part that the shape and the values break together, if any.
        fn misfit(_shape: &Shape, _values: &[Value]) -> Option<&'static str> {
            None
        }
    }
}
use row::{Kind, Row, Value};

/// The columns are read by their types, so this names a mistake in this crate.
const MISTYPED: &str = "values of other types than the columns";

const GEOMETRY: &str = "geometry";
const BBOX: &str = "bbox";
const SIDES: [&str; 4] = ["xmin", "ymin", "xmax", "ymax"];

/// A part whose rows are flat shapes on the map.
pub trait FlatPart: Row {
    /// The name of the part.
    const NAME: &'static str;
    /// The version of the part.
    const VERSION: u32;

    /// The rule the row breaks, if any: its shape or a number. Writing it would fail.
    fn fault(&self) -> Option<&'static str> {
        fault::<Self>(self.shape(), &self.values())
    }

    /// Writes the part's file, its rows ordered by area.
    ///
    /// # Errors
    ///
    /// [`PackError::BadRow`] for a shape or number that breaks a rule, [`PackError::Invalid`] when the
    /// file cannot be written.
    fn write(rows: &[Self], file: &mut File) -> Result<(), PackError> {
        let part = part::<Self>();
        for (i, row) in rows.iter().enumerate() {
            row.fault()
                .map_or(Ok(()), |why| Err(part.bad_row(i, why)))?;
        }
        let block = |row: &&Self| {
            let [west, south, east, north] = row.shape().sides();
            block_of(f32::midpoint(west, east), f32::midpoint(south, north))
        };
        let mut rows: Vec<&Self> = rows.iter().collect();
        rows.sort_by_key(block);

        let values: Vec<Vec<Value>> = rows.iter().map(|r| r.values()).collect();
        let mut columns: Vec<(Field, ArrayRef)> = (Self::COLUMNS.iter().enumerate())
            .map(|(i, (name, kind))| column(name, array(*kind, values.iter().map(|v| &v[i]))))
            .collect();
        let shapes = rows.iter().map(|r| r.shape().to_wkb());
        columns.push(column(
            GEOMETRY,
            Arc::new(BinaryArray::from_iter_values(shapes)),
        ));
        let sides: Vec<[f32; 4]> = rows.iter().map(|r| r.shape().sides()).collect();
        let boxes = (0..4)
            .map(|i| -> ArrayRef {
                Arc::new(Float32Array::from_iter_values(sides.iter().map(|s| s[i])))
            })
            .collect();
        let boxes = StructArray::new(bbox_fields(), boxes, None);
        columns.push(column(BBOX, Arc::new(boxes)));

        let kinds: BTreeSet<&str> = rows.iter().map(|r| r.shape().kind()).collect();
        let geo = ("geo".to_owned(), geo(&kinds));
        let starts = block_starts(rows.iter().map(block));
        write(file, part, columns, starts, vec![geo])
    }

    /// Reads all rows.
    ///
    /// # Errors
    ///
    /// [`PackError::Io`] when the file cannot be opened, [`PackError::Invalid`] when it is no such part,
    /// [`PackError::BadRow`] for a row that breaks a rule.
    fn read(path: &Path) -> Result<Vec<Self>, PackError> {
        read(open::<Self>(path)?, None)
    }

    /// Reads the rows whose shape's box touches `area`.
    ///
    /// # Errors
    ///
    /// As [`FlatPart::read`].
    fn read_area(path: &Path, area: &Area) -> Result<Vec<Self>, PackError> {
        let table = open::<Self>(path)?;
        let groups =
            table.groups_touching(["bbox.xmin", "bbox.ymin", "bbox.xmax", "bbox.ymax"], area);
        let mut rows = read(table, Some(groups))?;
        rows.retain(|row: &Self| area.touches(row.shape().sides()));
        Ok(rows)
    }
}

pub(crate) const fn part<T: FlatPart>() -> PartId {
    PartId {
        name: T::NAME,
        version: T::VERSION,
    }
}

fn bbox_fields() -> Fields {
    SIDES
        .iter()
        .map(|side| Field::new(*side, DataType::Float32, false))
        .collect()
}

/// The GeoParquet metadata of a file with these kinds of shapes.
fn geo(kinds: &BTreeSet<&str>) -> String {
    let covering: serde_json::Map<_, _> = SIDES
        .iter()
        .map(|side| ((*side).to_owned(), serde_json::json!([BBOX, side])))
        .collect();
    serde_json::json!({
        "version": "1.1.0",
        "primary_column": GEOMETRY,
        "columns": {GEOMETRY: {
            "encoding": "WKB",
            "geometry_types": kinds,
            "crs": null,
            "covering": {BBOX: covering},
        }},
    })
    .to_string()
}

/// The rule a row breaks, if any.
fn fault<T: FlatPart>(shape: &Shape, values: &[Value]) -> Option<&'static str> {
    let no_number = |v: &Value| matches!(v, Value::Number(n) if !n.is_finite());
    if !T::SHAPES.contains(&shape.kind()) {
        Some("a kind of shape the part does not have")
    } else if values.iter().any(no_number) {
        Some("a value that is no number")
    } else {
        shape.fault().or_else(|| T::misfit(shape, values))
    }
}

/// The values of one column. A value of another type cannot occur and would be left out.
fn array<'a>(kind: Kind, values: impl Iterator<Item = &'a Value>) -> ArrayRef {
    match kind {
        Kind::Count => Arc::new(UInt32Array::from_iter_values(values.filter_map(
            |v| match v {
                Value::Count(n) => Some(*n),
                _ => None,
            },
        ))),
        Kind::Number => Arc::new(Float32Array::from_iter_values(values.filter_map(
            |v| match v {
                Value::Number(n) => Some(*n),
                _ => None,
            },
        ))),
        Kind::Flag => Arc::new(BooleanArray::from_iter(values.filter_map(|v| match v {
            Value::Flag(b) => Some(Some(*b)),
            _ => None,
        }))),
        Kind::Text => Arc::new(StringArray::from_iter_values(values.filter_map(
            |v| match v {
                Value::Text(t) => Some(t),
                _ => None,
            },
        ))),
        Kind::Counts => {
            let lists: Vec<&[u32]> = values
                .filter_map(|v| match v {
                    Value::Counts(n) => Some(&n[..]),
                    _ => None,
                })
                .collect();
            list::<UInt32Type>(lists.into_iter())
        }
    }
}

fn open<T: FlatPart>(path: &Path) -> Result<Table, PackError> {
    let mut want: Vec<(&str, DataType)> = (T::COLUMNS.iter())
        .map(|(name, kind)| {
            let kind = match kind {
                Kind::Count => DataType::UInt32,
                Kind::Number => DataType::Float32,
                Kind::Flag => DataType::Boolean,
                Kind::Text => DataType::Utf8,
                Kind::Counts => list_type::<UInt32Type>(),
            };
            (*name, kind)
        })
        .collect();
    want.push((GEOMETRY, DataType::Binary));
    want.push((BBOX, DataType::Struct(bbox_fields())));
    Table::open(path, part::<T>(), &want)
}

fn read<T: FlatPart>(table: Table, groups: Option<Vec<usize>>) -> Result<Vec<T>, PackError> {
    let part = part::<T>();
    let mut rows = Vec::new();
    table.read(groups, |first, batch| {
        let mut values = vec![Vec::with_capacity(T::COLUMNS.len()); batch.num_rows()];
        for (i, (_, kind)) in T::COLUMNS.iter().enumerate() {
            let column: Box<dyn Fn(usize) -> Value> = match kind {
                Kind::Count => {
                    let held = numbers::<UInt32Type>(batch, i)?;
                    Box::new(|row| Value::Count(held[row]))
                }
                Kind::Number => {
                    let held = numbers::<Float32Type>(batch, i)?;
                    Box::new(|row| Value::Number(held[row]))
                }
                Kind::Flag => {
                    let held = flags(batch, i)?;
                    Box::new(|row| Value::Flag(held.value(row)))
                }
                Kind::Text => {
                    let held = texts(batch, i)?;
                    Box::new(|row| Value::Text(held.value(row).to_owned()))
                }
                Kind::Counts => {
                    let held: Vec<&[u32]> = lists::<UInt32Type>(batch, i)?.collect();
                    Box::new(move |row| Value::Counts(held[row].to_vec()))
                }
            };
            for (row, values) in values.iter_mut().enumerate() {
                values.push(column(row));
            }
        }
        let shapes = binaries(batch, T::COLUMNS.len())?;
        for (i, values) in values.into_iter().enumerate() {
            let bad = |why| part.bad_row(first + i, why);
            let shape = Shape::parse(shapes.value(i)).map_err(bad)?;
            fault::<T>(&shape, &values).map_or(Ok(()), |why| Err(bad(why)))?;
            rows.push(T::of(shape, &values).map_err(bad)?);
        }
        Ok(())
    })?;
    Ok(rows)
}

/// An enum stored by the names of its variants.
macro_rules! named {
    ($(#[$doc:meta])* $name:ident { $($(#[$of:meta])* $variant:ident = $text:literal,)+ }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($(#[$of])* $variant,)+ }

        impl $name {
            const fn text(self) -> &'static str {
                match self { $(Self::$variant => $text,)+ }
            }

            fn parse(text: &str) -> Result<Self, &'static str> {
                match text {
                    $($text => Ok(Self::$variant),)+
                    _ => Err("a kind that is not known"),
                }
            }
        }
    };
}

named! {
    /// What a building is for.
    BuildingKind {
        /// Houses, sheds, slums.
        Residential = "residential",
        /// Shops, markets, fuel stations.
        Commercial = "commercial",
        /// Barracks, towers, bunkers.
        Military = "military",
        /// Factories, warehouses, tanks.
        Industrial = "industrial",
        /// Power, communication, utilities.
        Infrastructure = "infrastructure",
        /// Airports, seaports, piers.
        Transport = "transport",
        /// Churches, chapels, calvaries.
        Religious = "religious",
        /// Ruins of any building.
        Ruin = "ruin",
        /// Containers, graves, pipes, benches.
        Clutter = "clutter",
    }
}

named! {
    /// Who can use a road.
    RoadClass {
        /// Paved.
        Main = "main",
        /// Unpaved, still for vehicles.
        Track = "track",
        /// For walking only.
        Path = "path",
    }
}

named! {
    /// Water above the sea.
    WaterKind {
        /// Standing water.
        Pond = "pond",
        /// Flowing water.
        River = "river",
        /// The game's files do not say which.
        Unknown = "unknown",
    }
}

named! {
    /// What a place on the map is.
    PlaceKind {
        /// A named location: a town, a hill, a bay.
        Location = "location",
        /// An icon the game's map shows for an object.
        Icon = "icon",
        /// A runway.
        Runway = "runway",
        /// The way from the runway to the stands.
        TaxiIn = "taxi_in",
        /// The way from the stands to the runway.
        TaxiOff = "taxi_off",
        /// A bridge.
        Bridge = "bridge",
    }
}

named! {
    /// What a wall-like object is.
    WallKind {
        /// A solid wall.
        Wall = "wall",
        /// A fence one can see through.
        Fence = "fence",
        /// Sandbags, barriers, razor wire.
        Fortification = "fortification",
        /// A mound, a pipe, a training obstacle.
        Other = "other",
    }
}

/// One placed building.
#[derive(Debug, Clone, PartialEq)]
pub struct Building {
    /// Its footprint, an area.
    pub shape: Shape,
    /// The number of its object: its place in [`Objects`](crate::Objects), not its `id`.
    pub object: u32,
    /// Its height in metres.
    pub height_m: f32,
    /// What it is for.
    pub kind: BuildingKind,
    /// How many floors it has, 0 when it is not known.
    pub floors: u32,
    /// Whether soldiers can go inside.
    pub enterable: bool,
}

/// One road.
#[derive(Debug, Clone, PartialEq)]
pub struct Road {
    /// Its centre line, or the area that is paved.
    pub shape: Shape,
    /// Who can use it.
    pub class: RoadClass,
    /// Its width in metres, 0 when it is not known.
    pub width_m: f32,
}

/// One cell of the game's forest grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Forest {
    /// The square it covers.
    pub shape: Shape,
    /// How dense the trees are at the south-west, south-east, north-west and north-east corner.
    pub corners: [f32; 4],
}

/// One pond or river. The sea is where the heights are below 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Water {
    /// Its area.
    pub shape: Shape,
    /// What it is.
    pub kind: WaterKind,
}

/// One named place, map icon, runway, taxi route or bridge.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Where it is.
    pub shape: Shape,
    /// What it is.
    pub kind: PlaceKind,
    /// The name shown to people, may be empty.
    pub name: String,
    /// The game's own word for the kind, such as `NameVillage` or `bunker`, may be empty.
    pub detail: String,
    /// Half its size in metres, across and along its direction (east and north when `angle` is 0),
    /// as the game gives it. 0 when it has none.
    pub size: [f32; 2],
    /// How far it is turned, in degrees clockwise from north.
    pub angle: f32,
}

/// One wall or fence.
#[derive(Debug, Clone, PartialEq)]
pub struct Wall {
    /// Its centre line.
    pub shape: Shape,
    /// The number of its object: its place in [`Objects`](crate::Objects), not its `id`.
    pub object: u32,
    /// What it is.
    pub kind: WallKind,
    /// Its width in metres.
    pub width_m: f32,
    /// Whether it is of military issue.
    pub military: bool,
}

/// One rock formation, or one rock.
#[derive(Debug, Clone, PartialEq)]
pub struct Rock {
    /// Its outline.
    pub shape: Shape,
    /// How many rocks it stands for.
    pub rocks: u32,
    /// How far above the ground it is cut, in metres.
    pub cut_m: f32,
    /// The number of the object each edge of the outline belongs to, in the order of the ring: its
    /// place in [`Objects`](crate::Objects), not its `id`.
    pub edges: Vec<u32>,
}

/// One large rock formation or rock, simplified.
#[derive(Debug, Clone, PartialEq)]
pub struct RockArea {
    /// Its outline.
    pub shape: Shape,
    /// How many rocks it stands for.
    pub rocks: u32,
}

impl FlatPart for Building {
    const NAME: &'static str = "buildings";
    const VERSION: u32 = 2;
}

impl Row for Building {
    const SHAPES: &'static [&'static str] = &["Polygon"];
    const COLUMNS: &'static [(&'static str, Kind)] = &[
        ("object", Kind::Count),
        ("height_m", Kind::Number),
        ("kind", Kind::Text),
        ("floors", Kind::Count),
        ("enterable", Kind::Flag),
    ];

    fn shape(&self) -> &Shape {
        &self.shape
    }

    fn values(&self) -> Vec<Value> {
        vec![
            Value::Count(self.object),
            Value::Number(self.height_m),
            Value::Text(self.kind.text().to_owned()),
            Value::Count(self.floors),
            Value::Flag(self.enterable),
        ]
    }

    fn of(shape: Shape, values: &[Value]) -> Result<Self, &'static str> {
        let [Value::Count(object), Value::Number(height_m), Value::Text(kind), Value::Count(floors), Value::Flag(enterable)] =
            values
        else {
            return Err(MISTYPED);
        };
        Ok(Self {
            shape,
            object: *object,
            height_m: *height_m,
            kind: BuildingKind::parse(kind)?,
            floors: *floors,
            enterable: *enterable,
        })
    }
}

impl FlatPart for Road {
    const NAME: &'static str = "roads";
    const VERSION: u32 = 1;
}

impl Row for Road {
    const SHAPES: &'static [&'static str] = &["LineString", "Polygon"];
    const COLUMNS: &'static [(&'static str, Kind)] =
        &[("class", Kind::Text), ("width_m", Kind::Number)];

    fn shape(&self) -> &Shape {
        &self.shape
    }

    fn values(&self) -> Vec<Value> {
        vec![
            Value::Text(self.class.text().to_owned()),
            Value::Number(self.width_m),
        ]
    }

    fn of(shape: Shape, values: &[Value]) -> Result<Self, &'static str> {
        let [Value::Text(class), Value::Number(width_m)] = values else {
            return Err(MISTYPED);
        };
        Ok(Self {
            shape,
            class: RoadClass::parse(class)?,
            width_m: *width_m,
        })
    }
}

impl FlatPart for Forest {
    const NAME: &'static str = "forest";
    const VERSION: u32 = 2;
}

impl Row for Forest {
    const SHAPES: &'static [&'static str] = &["Polygon"];
    const COLUMNS: &'static [(&'static str, Kind)] = &[
        ("sw", Kind::Number),
        ("se", Kind::Number),
        ("nw", Kind::Number),
        ("ne", Kind::Number),
    ];

    fn shape(&self) -> &Shape {
        &self.shape
    }

    fn values(&self) -> Vec<Value> {
        self.corners.map(Value::Number).to_vec()
    }

    fn of(shape: Shape, values: &[Value]) -> Result<Self, &'static str> {
        let [Value::Number(sw), Value::Number(se), Value::Number(nw), Value::Number(ne)] = values
        else {
            return Err(MISTYPED);
        };
        Ok(Self {
            shape,
            corners: [*sw, *se, *nw, *ne],
        })
    }
}

impl FlatPart for Water {
    const NAME: &'static str = "water";
    const VERSION: u32 = 1;
}

impl Row for Water {
    const SHAPES: &'static [&'static str] = &["Polygon"];
    const COLUMNS: &'static [(&'static str, Kind)] = &[("kind", Kind::Text)];

    fn shape(&self) -> &Shape {
        &self.shape
    }

    fn values(&self) -> Vec<Value> {
        vec![Value::Text(self.kind.text().to_owned())]
    }

    fn of(shape: Shape, values: &[Value]) -> Result<Self, &'static str> {
        let [Value::Text(kind)] = values else {
            return Err(MISTYPED);
        };
        Ok(Self {
            shape,
            kind: WaterKind::parse(kind)?,
        })
    }
}

impl FlatPart for Place {
    const NAME: &'static str = "places";
    const VERSION: u32 = 1;
}

impl Row for Place {
    const SHAPES: &'static [&'static str] = &["Point", "LineString", "Polygon"];
    const COLUMNS: &'static [(&'static str, Kind)] = &[
        ("kind", Kind::Text),
        ("name", Kind::Text),
        ("detail", Kind::Text),
        ("size_a", Kind::Number),
        ("size_b", Kind::Number),
        ("angle", Kind::Number),
    ];

    fn shape(&self) -> &Shape {
        &self.shape
    }

    fn values(&self) -> Vec<Value> {
        vec![
            Value::Text(self.kind.text().to_owned()),
            Value::Text(self.name.clone()),
            Value::Text(self.detail.clone()),
            Value::Number(self.size[0]),
            Value::Number(self.size[1]),
            Value::Number(self.angle),
        ]
    }

    fn of(shape: Shape, values: &[Value]) -> Result<Self, &'static str> {
        let [Value::Text(kind), Value::Text(name), Value::Text(detail), Value::Number(size_a), Value::Number(size_b), Value::Number(angle)] =
            values
        else {
            return Err(MISTYPED);
        };
        Ok(Self {
            shape,
            kind: PlaceKind::parse(kind)?,
            name: name.clone(),
            detail: detail.clone(),
            angle: *angle,
            size: [*size_a, *size_b],
        })
    }
}

impl FlatPart for Wall {
    const NAME: &'static str = "walls";
    const VERSION: u32 = 2;
}

impl Row for Wall {
    const SHAPES: &'static [&'static str] = &["LineString"];
    const COLUMNS: &'static [(&'static str, Kind)] = &[
        ("object", Kind::Count),
        ("kind", Kind::Text),
        ("width_m", Kind::Number),
        ("military", Kind::Flag),
    ];

    fn shape(&self) -> &Shape {
        &self.shape
    }

    fn values(&self) -> Vec<Value> {
        vec![
            Value::Count(self.object),
            Value::Text(self.kind.text().to_owned()),
            Value::Number(self.width_m),
            Value::Flag(self.military),
        ]
    }

    fn of(shape: Shape, values: &[Value]) -> Result<Self, &'static str> {
        let [Value::Count(object), Value::Text(kind), Value::Number(width_m), Value::Flag(military)] =
            values
        else {
            return Err(MISTYPED);
        };
        Ok(Self {
            shape,
            object: *object,
            kind: WallKind::parse(kind)?,
            width_m: *width_m,
            military: *military,
        })
    }
}

impl FlatPart for Rock {
    const NAME: &'static str = "rocks";
    const VERSION: u32 = 2;
}

impl Row for Rock {
    const SHAPES: &'static [&'static str] = &["Polygon"];
    const COLUMNS: &'static [(&'static str, Kind)] = &[
        ("rocks", Kind::Count),
        ("cut_m", Kind::Number),
        ("edges", Kind::Counts),
    ];

    fn shape(&self) -> &Shape {
        &self.shape
    }

    fn values(&self) -> Vec<Value> {
        vec![
            Value::Count(self.rocks),
            Value::Number(self.cut_m),
            Value::Counts(self.edges.clone()),
        ]
    }

    fn of(shape: Shape, values: &[Value]) -> Result<Self, &'static str> {
        let [Value::Count(rocks), Value::Number(cut_m), Value::Counts(edges)] = values else {
            return Err(MISTYPED);
        };
        Ok(Self {
            shape,
            rocks: *rocks,
            cut_m: *cut_m,
            edges: edges.clone(),
        })
    }

    fn misfit(shape: &Shape, values: &[Value]) -> Option<&'static str> {
        match (shape, values) {
            (Shape::Area(rings), [.., Value::Counts(edges)]) => match &rings[..] {
                [ring] if ring.len() == edges.len() => None,
                [_] => Some("not one object for each edge"),
                _ => Some("an outline with a hole"),
            },
            _ => Some(MISTYPED),
        }
    }
}

impl FlatPart for RockArea {
    const NAME: &'static str = "rock_areas";
    const VERSION: u32 = 2;
}

impl Row for RockArea {
    const SHAPES: &'static [&'static str] = &["Polygon"];
    const COLUMNS: &'static [(&'static str, Kind)] = &[("rocks", Kind::Count)];

    fn shape(&self) -> &Shape {
        &self.shape
    }

    fn values(&self) -> Vec<Value> {
        vec![Value::Count(self.rocks)]
    }

    fn of(shape: Shape, values: &[Value]) -> Result<Self, &'static str> {
        let [Value::Count(rocks)] = values else {
            return Err(MISTYPED);
        };
        Ok(Self {
            shape,
            rocks: *rocks,
        })
    }

    fn misfit(shape: &Shape, _values: &[Value]) -> Option<&'static str> {
        match shape {
            Shape::Area(rings) if rings.len() > 1 => Some("an outline with a hole"),
            _ => None,
        }
    }
}
