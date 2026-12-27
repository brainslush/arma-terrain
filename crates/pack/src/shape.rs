//! Shapes on the map, and how they are stored: well-known binary (WKB).

/// A shape on the map in world metres, each point as east and north.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// One point.
    Point([f32; 2]),
    /// An open line of two points or more.
    Line(Vec<[f32; 2]>),
    /// An area: the outer ring, then its holes. A ring has three points or more, and the first is
    /// not repeated at the end.
    Area(Vec<Vec<[f32; 2]>>),
}

const POINT: u32 = 1;
const LINE: u32 = 2;
const AREA: u32 = 3;

impl Shape {
    /// The name of the kind of shape in GeoParquet.
    pub(crate) const fn kind(&self) -> &'static str {
        match self {
            Self::Point(_) => "Point",
            Self::Line(_) => "LineString",
            Self::Area(_) => "Polygon",
        }
    }

    fn points(&self) -> impl Iterator<Item = &[f32; 2]> {
        let (one, lines) = match self {
            Self::Point(p) => (Some(p), &[][..]),
            Self::Line(line) => (None, std::slice::from_ref(line)),
            Self::Area(rings) => (None, &rings[..]),
        };
        one.into_iter().chain(lines.iter().flatten())
    }

    /// Its west, south, east and north side.
    pub(crate) fn sides(&self) -> [f32; 4] {
        let none = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        self.points().fold(none, |[w, s, e, n], [x, y]| {
            [w.min(*x), s.min(*y), e.max(*x), n.max(*y)]
        })
    }

    /// The rule the shape breaks, if any.
    pub(crate) fn fault(&self) -> Option<&'static str> {
        if !self.points().flatten().all(|v| v.is_finite()) {
            return Some("a point that is no number");
        }
        match self {
            Self::Line(points) if points.len() < 2 => Some("a line of fewer than 2 points"),
            Self::Area(rings) if rings.is_empty() => Some("an area without a ring"),
            Self::Area(rings) if rings.iter().any(|r| r.len() < 3) => {
                Some("a ring of fewer than 3 points")
            }
            Self::Area(rings) if rings.iter().any(|r| r.first() == r.last()) => {
                Some("a ring with its first point repeated at the end")
            }
            _ => None,
        }
    }

    /// Writes the shape as WKB: little endian, 64-bit coordinates, rings closed.
    #[must_use]
    pub fn to_wkb(&self) -> Vec<u8> {
        fn count(out: &mut Vec<u8>, n: usize) {
            // A shape of 2^32 points would not fit in memory.
            out.extend(u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes());
        }
        fn points<'a>(out: &mut Vec<u8>, points: impl Iterator<Item = &'a [f32; 2]>) {
            for v in points.flatten() {
                out.extend(f64::from(*v).to_le_bytes());
            }
        }
        let mut out = vec![1];
        match self {
            Self::Point(point) => {
                out.extend(POINT.to_le_bytes());
                points(&mut out, std::iter::once(point));
            }
            Self::Line(line) => {
                out.extend(LINE.to_le_bytes());
                count(&mut out, line.len());
                points(&mut out, line.iter());
            }
            Self::Area(rings) => {
                out.extend(AREA.to_le_bytes());
                count(&mut out, rings.len());
                for ring in rings {
                    count(&mut out, ring.len() + 1);
                    points(&mut out, ring.iter().chain(ring.first()));
                }
            }
        }
        out
    }

    /// Reads WKB as [`Shape::to_wkb`] writes it.
    ///
    /// # Errors
    ///
    /// [`PackError::Invalid`](crate::PackError::Invalid) for anything else, also for a shape that breaks
    /// the rules of its kind.
    pub fn from_wkb(bytes: &[u8]) -> Result<Self, crate::PackError> {
        Self::parse(bytes).map_err(|why| crate::PackError::invalid("shape", why))
    }

    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        const SHORT: &str = "WKB that ends early";
        let mut rest = bytes;
        if rest.split_off_first() != Some(&1) {
            return Err("WKB that is not little endian");
        }
        let shape = match count(&mut rest).ok_or(SHORT)? {
            POINT => {
                let points = points(&mut rest, 1).ok_or(SHORT)?;
                Self::Point(*points.first().ok_or(SHORT)?)
            }
            LINE => {
                let n = count(&mut rest).ok_or(SHORT)?;
                Self::Line(points(&mut rest, n).ok_or(SHORT)?)
            }
            AREA => {
                let mut rings = Vec::new();
                for _ in 0..count(&mut rest).ok_or(SHORT)? {
                    let n = count(&mut rest).ok_or(SHORT)?;
                    let mut ring = points(&mut rest, n).ok_or(SHORT)?;
                    if ring.len() < 2 || ring.pop().as_ref() != ring.first() {
                        return Err("a ring that is not closed");
                    }
                    rings.push(ring);
                }
                Self::Area(rings)
            }
            _ => return Err("WKB of a shape that is no point, line or polygon"),
        };
        if !rest.is_empty() {
            return Err("WKB with bytes left over");
        }
        shape.fault().map_or(Ok(shape), Err)
    }
}

fn count(bytes: &mut &[u8]) -> Option<u32> {
    let (head, rest) = bytes.split_first_chunk()?;
    *bytes = rest;
    Some(u32::from_le_bytes(*head))
}

fn points(bytes: &mut &[u8], n: u32) -> Option<Vec<[f32; 2]>> {
    // Taken first, so that a wrong count cannot ask for more memory than there are bytes.
    let taken = bytes.split_off(..(n as usize).checked_mul(16)?)?;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "positions are 32-bit floats, 64 bits are only what WKB stores"
    )]
    let number = |b: &[u8; 8]| f64::from_le_bytes(*b) as f32;
    let (numbers, _) = taken.as_chunks::<8>();
    let (pairs, _) = numbers.as_chunks::<2>();
    Some(pairs.iter().map(|[x, y]| [number(x), number(y)]).collect())
}
