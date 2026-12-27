//! Runways: the paved ground along the line on which aircraft land.
//!
//! The config gives the touchdown point and the direction, but not where the runway ends or how
//! wide it is. The textures of the ground tell that.

use arma_terrain::{Airfield, Surfaces};

use crate::shape::length;

/// Words in the file names of the textures of paved ground.
const PAVED: [&str; 5] = ["concrete", "asphalt", "runway", "tarmac", "pavement"];
/// Unpaved stretches up to this are part of the runway, such as markings.
const GAP_M: f32 = 12.0;
const MAX_LENGTH_M: f32 = 6_000.0;
/// How far to each side of the axis paved ground is looked for.
const MAX_ASIDE_M: f32 = 200.0;
/// How far apart along the axis the width is measured.
const STATION_M: f32 = 8.0;
/// Ends narrower than this share of the runway's width are taxiways.
const WIDE: f32 = 0.6;
/// A point of a taxi route this close to the axis lies on the runway.
const ON_AXIS_M: f32 = 15.0;
/// The width where the ground does not tell it.
const TAXI_WIDTH_M: f32 = 30.0;
const MIN_LENGTH_M: f32 = 100.0;

/// The touchdown point, and the direction in which aircraft roll out, 1 m long.
struct Axis {
    from: [f32; 2],
    along: [f32; 2],
}

impl Axis {
    fn of(airfield: &Airfield) -> Option<Self> {
        let [x, y, _] = airfield.direction?;
        let n = length(&[x, y]);
        // The config's direction points out along the approach.
        (n.is_finite() && n > 1e-3).then_some(Self {
            from: airfield.touchdown?,
            along: [-x / n, -y / n],
        })
    }

    /// The point this far along the axis and to its right.
    fn point(&self, ahead: f32, right: f32) -> [f32; 2] {
        let ([x, y], [ax, ay]) = (self.from, self.along);
        [x + ax * ahead + ay * right, y + ay * ahead - ax * right]
    }

    /// How far a point is along the axis and to its right.
    fn local(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let ([x, y], [ax, ay]) = ([x - self.from[0], y - self.from[1]], self.along);
        [ax * x + ay * y, ay * x - ax * y]
    }
}

/// A runway: a rectangle along its axis.
pub struct Strip {
    axis: Axis,
    /// Where it starts and ends along the axis.
    ends: [f32; 2],
    /// How far its middle is to the right of the axis.
    offset: f32,
    width: f32,
}

impl Strip {
    pub fn ring(&self) -> Vec<[f32; 2]> {
        let [start, end] = self.ends;
        let half = self.width / 2.0;
        let (left, right) = (self.offset - half, self.offset + half);
        let corners = [(start, left), (start, right), (end, right), (end, left)];
        corners.map(|(a, r)| self.axis.point(a, r)).to_vec()
    }

    /// Half the width and half the length.
    pub fn size(&self) -> [f32; 2] {
        [self.width / 2.0, (self.ends[1] - self.ends[0]) / 2.0]
    }

    /// Degrees clockwise from north.
    pub fn angle(&self) -> f32 {
        let [x, y] = self.axis.along;
        // Adding 0 turns -0 into 0.
        x.atan2(y).to_degrees().rem_euclid(360.0) + 0.0
    }

    fn long_enough(self) -> Option<Self> {
        (self.ends[1] - self.ends[0] >= MIN_LENGTH_M).then_some(self)
    }
}

/// The runway of an airfield: from the ground, whose samples lie `spacing_m` apart, else from
/// the taxi routes.
pub fn strip(airfield: &Airfield, ground: Option<&Surfaces>, spacing_m: f32) -> Option<Strip> {
    let paved = |point| ground.is_some_and(|g| is_paved(g, spacing_m, point));
    on_ground(Axis::of(airfield)?, paved, spacing_m / 2.0)
        .or_else(|| from_taxi(Axis::of(airfield)?, airfield))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "checked to be 0 or more; what is too large lies outside the world"
)]
fn is_paved(ground: &Surfaces, spacing_m: f32, point: [f32; 2]) -> bool {
    let [col, row] = point.map(|v| (v / spacing_m + 0.5).floor());
    if !(col >= 0.0 && row >= 0.0) {
        return false;
    }
    let texture = ground.at(col as u32, row as u32);
    texture.is_some_and(|t| {
        let file = t.as_str().rsplit('\\').next().unwrap_or_default();
        PAVED.iter().any(|word| file.contains(word))
    })
}

/// Distances from 0 up to `max`.
fn steps(step: f32, max: f32) -> impl Iterator<Item = f32> {
    let steps = (0..=u16::MAX).map(move |k| f32::from(k) * step);
    steps.take_while(move |d| *d <= max)
}

/// How far paved ground reaches in steps of `step`; 0 when it does not start paved.
fn reach(step: f32, max: f32, paved: impl Fn(f32) -> bool) -> f32 {
    let mut last = 0.0;
    if paved(0.0) {
        for d in steps(step, max) {
            if paved(d) {
                last = d;
            } else if d - last > GAP_M {
                break;
            }
        }
    }
    last
}

fn median(numbers: impl Iterator<Item = f32>) -> Option<f32> {
    let mut numbers: Vec<f32> = numbers.collect();
    numbers.sort_by(f32::total_cmp);
    numbers.get(numbers.len() / 2).copied()
}

fn on_ground(axis: Axis, paved: impl Fn([f32; 2]) -> bool, step: f32) -> Option<Strip> {
    let ahead = reach(step, MAX_LENGTH_M, |d| paved(axis.point(d, 0.0)));
    let behind = reach(step, MAX_LENGTH_M, |d| paved(axis.point(-d, 0.0)));
    // Where the axis is paved: how far along it, and how far to the left and right.
    let mut stations = Vec::new();
    let mut last_station = 0.0;
    for d in steps(STATION_M, ahead + behind) {
        let at = d - behind;
        last_station = at;
        if paved(axis.point(at, 0.0)) {
            let left = reach(step, MAX_ASIDE_M, |r| paved(axis.point(at, -r)));
            let right = reach(step, MAX_ASIDE_M, |r| paved(axis.point(at, r)));
            stations.push((at, left, right));
        }
    }
    let width = median(stations.iter().map(|(_, left, right)| left + right))?;
    stations.retain(|(_, left, right)| left + right >= WIDE * width);
    let (first, last) = (stations.first()?.0, stations.last()?.0);
    let offset = median(stations.iter().map(|(_, left, right)| (right - left) / 2.0))?;
    // The walks stop at the last paved point; the edge is half a step further on average.
    let start = if first <= -behind {
        -behind - step / 2.0
    } else {
        first - STATION_M / 2.0
    };
    let end = if last >= last_station {
        ahead + step / 2.0
    } else {
        last + STATION_M / 2.0
    };
    let strip = Strip {
        axis,
        ends: [start, end],
        offset,
        width: width + step,
    };
    strip.long_enough()
}

fn from_taxi(axis: Axis, airfield: &Airfield) -> Option<Strip> {
    let mut ends = [0.0_f32; 2];
    for point in airfield.taxi_in.iter().chain(&airfield.taxi_off) {
        let [ahead, right] = axis.local(*point);
        if right.abs() <= ON_AXIS_M {
            ends = [ends[0].min(ahead), ends[1].max(ahead)];
        }
    }
    let strip = Strip {
        axis,
        ends,
        offset: 0.0,
        width: TAXI_WIDTH_M,
    };
    strip.long_enough()
}
