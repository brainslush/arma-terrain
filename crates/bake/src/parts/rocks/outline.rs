//! The outline round parts of rocks.

use std::collections::{BTreeSet, HashMap};

use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};

use super::cut::Ring;

/// Neighbours closer than this are one outline, in metres.
pub const GAP_M: f64 = 0.6;
/// How far an outline may be off after leaving out points, in metres.
const TOLERANCE_M: f64 = 0.15;
/// An outline that this much would still spoil keeps all its points, in metres.
const FINEST_M: f64 = 0.002;
/// How far a shape may be off while it is worked on, in metres.
const FINE_M: f64 = 0.005;
/// Half the width up to which rock is a mere hair, in metres. It goes, since its two sides would
/// cross once positions are rounded.
const HAIR_M: f64 = 0.005;
/// Nobody hides behind anything shorter, in metres.
const SHORTEST_M: f64 = 0.6;
/// The angle between two points of a round corner, in radians.
const ROUND: f64 = 0.25;

/// Part of the cut through a rock.
pub struct Part {
    /// The number of its object.
    pub object: u32,
    pub ring: Ring,
}

/// The outline of one rock or of several.
pub struct Outline {
    /// Against the clock, from the southernmost point on.
    pub ring: Vec<[f32; 2]>,
    /// The object of each edge.
    pub edges: Vec<u32>,
    /// The objects it stands for.
    pub rocks: BTreeSet<u32>,
}

/// The outlines round these parts without those that are too small; `None` when the parts are so
/// thin that nothing is round them.
pub fn outlines(parts: &[Part]) -> Option<Vec<Outline>> {
    let corners = || parts.iter().flat_map(|p| &p.ring);
    // Numbers near 0 are the most exact.
    let origin: [f64; 2] = [0, 1].map(|i| corners().map(|p| p[i]).fold(f64::INFINITY, f64::min));
    let shapes = parts.iter().map(|part| {
        let ring = part.ring.iter();
        vec![ring.map(|p| [p[0] - origin[0], p[1] - origin[1]]).collect()]
    });
    let rings = joined(&shapes.collect());
    if rings.is_empty() {
        return None;
    }
    let near = Near::new(parts);
    let alone = rings.len() == 1;
    let outlines = rings.into_iter().filter_map(|ring| {
        let ring = simplified(ring, origin, TOLERANCE_M, |_| true);
        if !is_long(&ring) {
            return None;
        }
        let edges = near.owners(&ring);
        let mut rocks: BTreeSet<u32> = edges.iter().copied().collect();
        let inside = parts
            .iter()
            .filter(|p| alone || contains(&ring, middle(&p.ring)));
        rocks.extend(inside.map(|p| p.object));
        Some(Outline { ring, edges, rocks })
    });
    Some(outlines.collect())
}

/// The side of a cell of [`Near`], in metres.
const CELL_M: f64 = 2.0;

/// Finds the part nearest to a point.
struct Near<'a> {
    parts: &'a [Part],
    /// The parts whose box reaches into a cell.
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl<'a> Near<'a> {
    fn new(parts: &'a [Part]) -> Self {
        let mut cells: HashMap<_, Vec<usize>> = HashMap::new();
        for (i, part) in parts.iter().enumerate() {
            let [west, south, east, north] = sides(&part.ring);
            for x in cell(west)..=cell(east) {
                for y in cell(south)..=cell(north) {
                    cells.entry((x, y)).or_default().push(i);
                }
            }
        }
        Self { parts, cells }
    }

    /// The object of the part nearest to the middle of each edge; of several, the first one.
    fn owners(&self, ring: &[[f32; 2]]) -> Vec<u32> {
        let next = ring.iter().skip(1).chain(ring.first());
        let edges = ring.iter().zip(next);
        let middles = edges.map(|(a, b)| [0, 1].map(|i| f64::midpoint(a[i].into(), b[i].into())));
        middles.map(|p| self.owner(p)).collect()
    }

    fn owner(&self, point: [f64; 2]) -> u32 {
        let (x, y) = (cell(point[0]), cell(point[1]));
        let around = (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).map(move |y| (x, y)));
        let around = around.filter_map(|at| self.cells.get(&at)).flatten();
        let nearest = |parts: &mut dyn Iterator<Item = usize>| {
            let far = parts.map(|i| (distance(&self.parts[i].ring, point), i));
            far.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        };
        // The cells around hold all parts up to one cell away.
        let close = nearest(&mut around.copied()).filter(|n| n.0 <= CELL_M);
        let found = close.or_else(|| nearest(&mut (0..self.parts.len())));
        found.map_or(0, |(_, i)| self.parts[i].object)
    }
}

fn cell(metres: f64) -> i64 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the cells of a map are few, and a cast ends at the limits"
    )]
    let cell = (metres / CELL_M).floor() as i64;
    cell
}

/// The west, south, east and north side of the box round points.
pub fn sides<'a, T: Copy + Into<f64> + 'a>(
    points: impl IntoIterator<Item = &'a [T; 2]>,
) -> [f64; 4] {
    let none = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    points.into_iter().fold(none, |[w, s, e, n], [x, y]| {
        let (x, y) = ((*x).into(), (*y).into());
        [w.min(x), s.min(y), e.max(x), n.max(y)]
    })
}

/// A point inside a convex ring.
fn middle(ring: &[[f64; 2]]) -> [f64; 2] {
    let mut count = 0.0;
    let mut sum = [0.0; 2];
    for point in ring {
        count += 1.0;
        sum = [sum[0] + point[0], sum[1] + point[1]];
    }
    sum.map(|v| v / count)
}

/// Whether a point is inside a ring.
fn contains<T: Copy + Into<f64>>(ring: &[[T; 2]], [x, y]: [f64; 2]) -> bool {
    let next = ring.iter().skip(1).chain(ring.first());
    let crossed = ring.iter().zip(next).filter(|(a, b)| {
        let [a, b] = [a, b].map(|p| p.map(Into::<f64>::into));
        (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0]
    });
    crossed.count() % 2 == 1
}

/// How far a point is from the area of a ring, 0 inside.
fn distance<T: Copy + Into<f64>>(ring: &[[T; 2]], point: [f64; 2]) -> f64 {
    if contains(ring, point) {
        return 0.0;
    }
    let next = ring.iter().skip(1).chain(ring.first());
    let edges = ring.iter().zip(next);
    let far = edges.map(|(a, b)| off_line(point, a.map(Into::into), b.map(Into::into)));
    far.fold(f64::INFINITY, f64::min)
}

impl Outline {
    /// Whether all of it is inside another outline.
    pub fn is_inside(&self, other: &Self) -> bool {
        const SAME_M: f64 = 1e-3;
        let mut points = self.ring.iter().map(|p| p.map(f64::from));
        points.all(|p| distance(&other.ring, p) <= SAME_M)
    }
}

/// The outer rings of all shapes together, with the gaps between them closed.
fn joined(shapes: &Vec<Vec<Ring>>) -> Vec<Ring> {
    let grow = |by: f64| OutlineStyle::new(by).line_join(LineJoin::Round(ROUND));
    let one = shapes.simplify_shape(FillRule::NonZero);
    let mut grown = one.outline(&grow(GAP_M / 2.0));
    for shape in &mut grown {
        // Without its holes, and without most points of its round corners: shrinking is slow.
        shape.truncate(1);
        for ring in shape {
            *ring = thinned(std::mem::take(ring), FINE_M);
        }
    }
    // What lay in a hole is now inside another shape.
    let grown = grown.simplify_shape(FillRule::NonZero);
    let shrunk = grown.outline(&grow(-GAP_M / 2.0 - HAIR_M));
    let whole = shrunk.outline(&grow(HAIR_M));
    let rings = whole.into_iter().filter_map(|s| s.into_iter().next());
    rings.filter(|ring| ring.len() >= 3).collect()
}

/// The area of a ring in square metres, below 0 when it runs with the clock.
pub fn area<T: Copy + Into<f64>>(ring: &[[T; 2]]) -> f64 {
    let ring = || ring.iter().map(|p| p.map(Into::<f64>::into));
    let next = ring().skip(1).chain(ring().take(1));
    let twice = ring().zip(next).map(|(a, b)| a[0] * b[1] - a[1] * b[0]);
    twice.sum::<f64>() / 2.0
}

/// Turns a ring against the clock and lets it start at its southernmost, then westernmost point.
fn in_order(mut ring: Ring) -> Ring {
    if area(&ring) < 0.0 {
        ring.reverse();
    }
    let south = |a: &[f64; 2], b: &[f64; 2]| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0]));
    let first = ring.iter().enumerate().min_by(|a, b| south(a.1, b.1));
    let first = first.map_or(0, |(i, _)| i);
    ring.rotate_left(first);
    ring
}

/// The ring in the world without the points that make little difference, in order.
///
/// The tolerance is halved until the ring does not cross itself and `fits`.
pub fn simplified(
    ring: Ring,
    origin: [f64; 2],
    mut tolerance: f64,
    fits: impl Fn(&[[f32; 2]]) -> bool,
) -> Vec<[f32; 2]> {
    let ring = in_order(ring);
    while tolerance > FINEST_M {
        let simple = placed(&thinned(ring.clone(), tolerance), origin);
        // The two sides of a thin rock may be closer to each other than the tolerance.
        if simple.len() >= 3 && !crosses_itself(&simple) && fits(&simple) {
            return simple;
        }
        tolerance /= 2.0;
    }
    placed(&ring, origin)
}

/// Whether two edges of a ring cross.
fn crosses_itself(ring: &[[f32; 2]]) -> bool {
    let ring: Vec<[f64; 2]> = ring.iter().map(|p| p.map(f64::from)).collect();
    let next = ring.iter().skip(1).chain(ring.first());
    let edges: Vec<[[f64; 2]; 2]> = ring.iter().zip(next).map(|(a, b)| [*a, *b]).collect();
    let boxes: Vec<[f64; 4]> = edges.iter().map(sides).collect();
    // Neighbours share a point, which is on neither side.
    near(&boxes, f64::MIN_POSITIVE).into_iter().any(|(a, b)| {
        let ([from, to], [start, end]) = (edges[a], edges[b]);
        side(from, to, start) * side(from, to, end) < 0.0
            && side(start, end, from) * side(start, end, to) < 0.0
    })
}

/// On which side of the line from `a` to `b` a point is: above 0 to the left, below to the right.
fn side(a: [f64; 2], b: [f64; 2], point: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0])
}

/// The ring without the points that are off by no more than this.
fn thinned(mut ring: Ring, tolerance: f64) -> Ring {
    let far = |p: &[f64; 2]| (p[0] - ring[0][0]).hypot(p[1] - ring[0][1]);
    let farthest = (1..ring.len()).max_by(|&a, &b| far(&ring[a]).total_cmp(&far(&ring[b])));
    let Some(farthest) = farthest else {
        return ring;
    };
    ring.push(ring[0]);
    let mut kept = vec![false; ring.len()];
    kept[0] = true;
    kept[farthest] = true;
    // Douglas and Peucker: between two kept points, the one farthest off is kept too.
    let mut open = vec![(0, farthest), (farthest, ring.len() - 1)];
    while let Some((from, to)) = open.pop() {
        let off = |i: usize| off_line(ring[i], ring[from], ring[to]);
        let worst = (from + 1..to).max_by(|&a, &b| off(a).total_cmp(&off(b)));
        if let Some(worst) = worst.filter(|&i| off(i) > tolerance) {
            kept[worst] = true;
            open.extend([(from, worst), (worst, to)]);
        }
    }
    let ends = [kept[..farthest].iter().filter(|k| **k).count(), 0];
    let mut kept = kept.into_iter();
    ring.retain(|_| kept.next() == Some(true));
    // The two points it began with were kept without asking.
    for at in ends {
        let around = [ring.len() - 1, 1].map(|step| ring[(at + step) % ring.len()]);
        if ring.len() > 3 && off_line(ring[at], around[0], around[1]) <= tolerance {
            ring.remove(at);
        }
    }
    in_order(ring)
}

/// How far a point is from the line between two others.
fn off_line(point: [f64; 2], from: [f64; 2], to: [f64; 2]) -> f64 {
    let line = [to[0] - from[0], to[1] - from[1]];
    let way = [point[0] - from[0], point[1] - from[1]];
    let square = line[0] * line[0] + line[1] * line[1];
    let along = (way[0] * line[0] + way[1] * line[1]) / square;
    let along = if along.is_finite() {
        along.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (way[0] - along * line[0]).hypot(way[1] - along * line[1])
}

/// The ring in the world, without points that have become the same.
fn placed(ring: &[[f64; 2]], origin: [f64; 2]) -> Vec<[f32; 2]> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "positions in a pack are 32-bit floats"
    )]
    let place = |p: &[f64; 2]| [0, 1].map(|i| (p[i] + origin[i]) as f32);
    let mut ring: Vec<[f32; 2]> = ring.iter().map(place).collect();
    ring.dedup();
    while ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
    ring
}

/// Whether the ring is an area long enough to hide behind.
fn is_long(ring: &[[f32; 2]]) -> bool {
    let apart = |a: &[f32; 2], b: &[f32; 2]| {
        let [x, y] = [0, 1].map(|i| f64::from(a[i]) - f64::from(b[i]));
        x.hypot(y) >= SHORTEST_M
    };
    ring.len() >= 3 && ring.iter().any(|a| ring.iter().any(|b| apart(a, b)))
}

/// The pairs of boxes closer to each other than `gap`.
pub fn near(boxes: &[[f64; 4]], gap: f64) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|&a, &b| boxes[a][0].total_cmp(&boxes[b][0]));
    let mut pairs = Vec::new();
    // Those that reach far enough east to be near the next one.
    let mut open: Vec<usize> = Vec::new();
    for next in order {
        let [west, south, _, north] = boxes[next];
        open.retain(|&i| west - boxes[i][2] < gap);
        pairs.extend(open.iter().filter_map(|&i| {
            let [_, other_south, east, other_north] = boxes[i];
            let across = (west - east).max(0.0);
            let along = (south - other_north).max(other_south - north).max(0.0);
            (across.hypot(along) < gap).then_some((i, next))
        }));
        open.push(next);
    }
    pairs
}
