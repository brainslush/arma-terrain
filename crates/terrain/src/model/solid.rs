//! The convex pieces a model is made of.

use std::collections::{HashMap, HashSet};

use super::{Bounds, LodKind, Mesh, Model};

/// How thick a surface without a volume is taken to be, in metres.
const SLAB_M: f32 = 0.1;
/// The view density of every model that is no plant.
const NO_PLANT: f32 = -100.0;
/// How much something hides per metre when nobody sees through it.
const OPAQUE: f32 = 100.0;
/// How far two planes may differ and be the same.
const SAME_PLANE: f32 = 1e-4;

/// A convex solid part of a model.
#[derive(Debug, Clone, PartialEq)]
pub struct SolidPiece {
    /// Whether it is the leaf of a door, which may stand open.
    pub door: bool,
    /// The box around it.
    pub bounds: Bounds,
    /// Its sides as `[a, b, c, d]`: a point is inside where `a*x + b*y + c*z <= d` for all.
    pub planes: Vec<[f32; 4]>,
}

impl Model {
    /// The solid parts of the model: from View Geometry, else from Geometry.
    ///
    /// Surfaces without a volume become slabs 0.1 m thick. Leaves of plants are no solid part,
    /// their wood is.
    #[must_use]
    pub fn solids(&self) -> Vec<SolidPiece> {
        let lod = self.lod(LodKind::ViewGeometry);
        let lod = lod.or_else(|| self.lod(LodKind::Geometry));
        let Some(mesh) = lod.and_then(|l| l.mesh.as_ref()) else {
            return Vec::new();
        };
        let thin_leaves = self.has_thin_leaves();
        let mut pieces = Vec::new();
        for part in parts(mesh) {
            if thin_leaves && part.is_leaves(mesh) {
                continue;
            }
            let faces: Vec<Vec<[f32; 3]>> =
                part.faces.iter().filter_map(|&f| mesh.corners(f)).collect();
            match piece(&faces) {
                Some(whole) => pieces.push(whole.with_door(part.door)),
                None => pieces.extend(
                    faces
                        .iter()
                        .filter_map(|f| piece(&slab(f)?))
                        .map(|p| p.with_door(part.door)),
                ),
            }
        }
        pieces
    }

    /// Whether the model is a plant one can look through.
    fn has_thin_leaves(&self) -> bool {
        let density = self.view_density;
        let plant = density.is_finite() && density < 0.0 && (density - NO_PLANT).abs() >= 1e-3;
        let coef = self
            .lod(LodKind::Geometry)
            .and_then(|l| l.property("viewdensitycoef"))
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|c| c.is_finite() && *c > 0.0);
        plant && -density / coef.unwrap_or(1.0) < OPAQUE
    }
}

impl Mesh {
    /// The corners of a face; `None` when one is no point in space.
    pub(super) fn corners(&self, face: usize) -> Option<Vec<[f32; 3]>> {
        let points = self.faces.get(face)?.points.iter();
        points
            .map(|&p| {
                let point = *self.points.get(p as usize)?;
                point.iter().all(|n| n.is_finite()).then_some(point)
            })
            .collect()
    }
}

impl SolidPiece {
    fn with_door(self, door: bool) -> Self {
        Self { door, ..self }
    }
}

/// Faces that belong together.
struct Part {
    faces: Vec<usize>,
    door: bool,
}

impl Part {
    fn is_leaves(&self, mesh: &Mesh) -> bool {
        let first = self.faces.first().and_then(|&f| mesh.faces.get(f));
        let material = first.and_then(|f| mesh.materials.get(f.material? as usize));
        let path = material.map_or("", |m| &m.path);
        path.is_empty() || path.to_lowercase().contains("foliage")
    }
}

/// The parts of a mesh: its selections `ComponentNN`, then all faces outside of them as one.
fn parts(mesh: &Mesh) -> Vec<Part> {
    let doors: Vec<HashSet<u32>> = mesh
        .selections
        .iter()
        .filter(|s| number(&s.name, "door_").is_some())
        .map(|s| s.points.iter().copied().collect())
        .collect();
    let mut parts = Vec::new();
    // Which part a point is in: the first that has it.
    let mut part_of = HashMap::new();
    for selection in &mesh.selections {
        if number(&selection.name, "component").is_none() {
            continue;
        }
        let points = &selection.points;
        for &point in points {
            part_of.entry(point).or_insert(parts.len());
        }
        parts.push(Part {
            faces: Vec::new(),
            door: doors.iter().any(|door| {
                let shared = points.iter().filter(|p| door.contains(p)).count();
                shared * 2 > points.len()
            }),
        });
    }
    let rest = parts.len();
    parts.push(Part {
        faces: Vec::new(),
        door: false,
    });
    for (i, face) in mesh.faces.iter().enumerate() {
        let part = face.points.first().and_then(|p| part_of.get(p));
        parts[part.copied().unwrap_or(rest)].faces.push(i);
    }
    parts.retain(|p| !p.faces.is_empty());
    parts
}

/// The number after `prefix` in a name such as `Component01`, when nothing else follows.
pub(super) fn number<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    let (head, digits) = name.split_at_checked(prefix.len())?;
    let is_number = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    (head.eq_ignore_ascii_case(prefix) && is_number).then_some(digits)
}

/// The convex piece with these faces; `None` when they enclose no volume.
fn piece(faces: &[Vec<[f32; 3]>]) -> Option<SolidPiece> {
    // Adding 0 turns -0 into 0, so that equal points are next to each other.
    let mut points: Vec<[f32; 3]> = faces.iter().flatten().map(|p| p.map(|n| n + 0.0)).collect();
    sort(&mut points);
    points.dedup();
    if points.len() < 4 {
        return None;
    }
    let mut bounds = Bounds {
        min: [f32::MAX; 3],
        max: [f32::MIN; 3],
    };
    let mut middle = [0.0; 3];
    #[expect(clippy::cast_precision_loss, reason = "a mean needs no exact count")]
    let share = 1.0 / points.len() as f32;
    for point in &points {
        for axis in 0..3 {
            bounds.min[axis] = bounds.min[axis].min(point[axis]);
            bounds.max[axis] = bounds.max[axis].max(point[axis]);
            middle[axis] += point[axis] * share;
        }
    }
    let mut planes = different(faces.iter().filter_map(|f| plane(f, middle)));
    sort(&mut planes);
    (planes.len() >= 4).then_some(SolidPiece {
        door: false,
        bounds,
        planes,
    })
}

/// The planes without those that are the same as an earlier one, as the triangles of one side
/// give.
fn different(planes: impl Iterator<Item = [f32; 4]>) -> Vec<[f32; 4]> {
    /// Planes are looked up in cells of this size, so that only near ones are compared.
    const CELL: f32 = SAME_PLANE * 10.0;
    let mut kept: Vec<[f32; 4]> = Vec::new();
    let mut cells: HashMap<[i64; 4], Vec<usize>> = HashMap::new();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "planes too far away for a cell number share the last one"
    )]
    let cell = |plane: [f32; 4], shift: f32| plane.map(|n| ((n + shift) / CELL).floor() as i64);
    for plane in planes {
        let (low, high) = (cell(plane, -SAME_PLANE), cell(plane, SAME_PLANE));
        // The same plane may lie across the border of a cell, on each of the four axes.
        let is_known = (0..16_u8).any(|corner| {
            let side = |axis: usize| corner >> axis & 1 == 1;
            if (0..4).any(|axis| side(axis) && low[axis] == high[axis]) {
                return false;
            }
            let near = [0, 1, 2, 3].map(|axis| if side(axis) { high } else { low }[axis]);
            let near = cells.get(&near).into_iter().flatten();
            near.filter_map(|&i| kept.get(i)).any(|known| {
                let mut pairs = known.iter().zip(&plane);
                pairs.all(|(a, b)| (a - b).abs() < SAME_PLANE)
            })
        });
        if !is_known {
            cells.entry(cell(plane, 0.0)).or_default().push(kept.len());
            kept.push(plane);
        }
    }
    kept
}

fn sort<const N: usize>(list: &mut [[f32; N]]) {
    list.sort_by(|a, b| {
        let mut orders = a.iter().zip(b).map(|(a, b)| a.total_cmp(b));
        orders
            .find(|o| o.is_ne())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// The unit vector across a face; `None` when its first three corners lie on a line.
fn normal(face: &[[f32; 3]]) -> Option<[f32; 3]> {
    let [a, b, c, ..] = face else {
        return None;
    };
    let across = cross(sub(*b, *a), sub(*c, *a));
    let length = dot(across, across).sqrt();
    (length.is_finite() && length > 1e-9).then(|| across.map(|n| n / length))
}

/// The plane of a face with `inner` on its inside.
fn plane(face: &[[f32; 3]], inner: [f32; 3]) -> Option<[f32; 4]> {
    let normal = normal(face)?;
    let distance = dot(normal, *face.first()?);
    let sign = if dot(normal, inner) > distance {
        -1.0
    } else {
        1.0
    };
    let [a, b, c] = normal.map(|n| n * sign);
    Some([a, b, c, distance * sign])
}

/// The faces of a slab with `face` in its middle.
fn slab(face: &[[f32; 3]]) -> Option<Vec<Vec<[f32; 3]>>> {
    let [right, forward, up] = normal(face)?.map(|n| n * (SLAB_M / 2.0));
    let shifted = |sign: f32| -> Vec<[f32; 3]> {
        let shift = |[x, y, z]: &[f32; 3]| [x + right * sign, y + forward * sign, z + up * sign];
        face.iter().map(shift).collect()
    };
    let (front, back) = (shifted(1.0), shifted(-1.0));
    let next = (1..face.len()).chain([0]);
    let edges = next.enumerate();
    let mut faces: Vec<_> = edges
        .map(|(i, j)| vec![front[i], front[j], back[j], back[i]])
        .collect();
    faces.extend([front, back]);
    Some(faces)
}

pub(super) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
