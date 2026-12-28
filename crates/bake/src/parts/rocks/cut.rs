//! The cut through a solid piece at a height above the ground.

use arma_terrain::HeightGrid;
use arma_terrain_pack::{Solid, Transform};

use crate::shape::{world_box, Box3};

/// The corners of a flat shape, east and north in metres.
pub type Ring = Vec<[f64; 2]>;

/// The ground and the sea.
pub struct Ground<'a> {
    heights: &'a HeightGrid,
    spacing: f64,
}

/// A flat part of the ground or the sea: its outline, and its height `p * x + q * y + c`.
struct Facet {
    ring: Ring,
    p: f64,
    q: f64,
    c: f64,
}

impl<'a> Ground<'a> {
    pub fn new(heights: &'a HeightGrid) -> Self {
        Self {
            heights,
            spacing: f64::from(heights.spacing_m()),
        }
    }

    /// The height of a sample; off the grid that of the nearest one.
    fn sample(&self, col: i64, row: i64) -> f64 {
        let on_grid = |at: i64, count: u32| {
            let last = i64::from(count) - 1;
            usize::try_from(at.min(last)).unwrap_or(0)
        };
        let cols = self.heights.cols();
        let place = on_grid(row, self.heights.rows()) * cols as usize + on_grid(col, cols);
        self.heights
            .samples()
            .get(place)
            .map_or(0.0, |h| (*h).into())
    }

    /// The parts of the ground and the sea under a box.
    fn under(&self, (min, max): Box3) -> Vec<Facet> {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the cells of a map are few, and a cast ends at the limits"
        )]
        let cell = |metres: f32| (f64::from(metres) / self.spacing).floor() as i64;
        let mut facets = Vec::new();
        for row in cell(min[1])..=cell(max[1]) {
            for col in cell(min[0])..=cell(max[0]) {
                self.cell(col, row, &mut facets);
            }
        }
        facets
    }

    /// The two triangles of a cell, which the game splits from the south-east to the north-west.
    fn cell(&self, col: i64, row: i64, facets: &mut Vec<Facet>) {
        #[expect(clippy::cast_precision_loss, reason = "the cells of a map are few")]
        let metres = |at: i64| at as f64 * self.spacing;
        let (west, east) = (metres(col), metres(col + 1));
        let (south, north) = (metres(row), metres(row + 1));
        let [sw, se] = [0, 1].map(|i| self.sample(col + i, row));
        let [nw, ne] = [0, 1].map(|i| self.sample(col + i, row + 1));
        let halves = [
            ([west, south], sw, (se - sw), (nw - sw)),
            ([east, north], ne, (ne - nw), (ne - se)),
        ];
        for ([x, y], height, to_east, to_north) in halves {
            let (p, q) = (to_east / self.spacing, to_north / self.spacing);
            let ground = Facet {
                ring: vec![[x, y], [east, south], [west, north]],
                p,
                q,
                c: height - p * x - q * y,
            };
            facets.extend(ground.with_sea());
        }
    }
}

impl Facet {
    /// The part above the sea, and the sea over the rest.
    fn with_sea(self) -> impl Iterator<Item = Self> {
        let Self { ring, p, q, c } = self;
        let sea = Self {
            ring: clip(&ring, [p, q], -c),
            p: 0.0,
            q: 0.0,
            c: 0.0,
        };
        let land = Self {
            ring: clip(&ring, [-p, -q], c),
            p,
            q,
            c,
        };
        [land, sea].into_iter().filter(|f| f.ring.len() >= 3)
    }
}

/// The convex parts of the cut through a solid piece, `above` metres over the ground or the sea.
pub fn cut(solid: &Solid, place: &Transform, ground: &Ground<'_>, above: f64) -> Vec<Ring> {
    let Some(sides) = sides(solid, place) else {
        return Vec::new();
    };
    let facets = ground.under(world_box(place, &[(solid.min, solid.max)]));
    let parts = facets.into_iter().map(|facet| {
        let height = facet.c + above;
        let mut ring = facet.ring;
        for [a, b, c, d] in &sides {
            ring = clip(&ring, [a + c * facet.p, b + c * facet.q], d - c * height);
            if ring.len() < 3 {
                break;
            }
        }
        ring
    });
    parts.filter(|ring| ring.len() >= 3).collect()
}

/// The sides of a placed piece as `[a, b, c, d]` in the world: inside is where
/// `a * x + b * y + c * z <= d` for all. `None` when the model is squashed flat.
fn sides(solid: &Solid, place: &Transform) -> Option<Vec<[f64; 4]>> {
    let axes = [place.x, place.y, place.z].map(|v| v.map(f64::from));
    let origin = place.origin.map(f64::from);
    // The inverse of the axes, but for the volume.
    let turned = [1, 2, 3].map(|i| cross(axes[i % 3], axes[(i + 1) % 3]));
    let volume = dot(axes[0], turned[0]);
    if !volume.is_normal() {
        return None;
    }
    let side = |plane: &[f32; 4]| {
        let [a, b, c, d] = plane.map(f64::from);
        let normal: [f64; 3] = std::array::from_fn(|i| {
            (a * turned[0][i] + b * turned[1][i] + c * turned[2][i]) / volume
        });
        [normal[0], normal[1], normal[2], d + dot(normal, origin)]
    };
    Some(solid.planes.iter().map(side).collect())
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The part of a convex ring where `a * x + b * y <= d`.
fn clip(ring: &[[f64; 2]], [a, b]: [f64; 2], d: f64) -> Ring {
    let over = |[x, y]: [f64; 2]| a * x + b * y - d;
    let mut out = Vec::with_capacity(ring.len() + 1);
    let next = ring.iter().skip(1).chain(ring.first());
    for (&from, &to) in ring.iter().zip(next) {
        let (start, end) = (over(from), over(to));
        if start <= 0.0 {
            out.push(from);
        }
        if (start < 0.0 && end > 0.0) || (start > 0.0 && end < 0.0) {
            let along = start / (start - end);
            out.push([0, 1].map(|i| from[i] + (to[i] - from[i]) * along));
        }
    }
    out
}
