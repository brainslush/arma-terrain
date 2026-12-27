//! Numbers written as sums.

/// The value of a text such as `(1 + 2) / 4`; `None` for anything but numbers, `+ - * /` and
/// brackets.
pub fn of_text(text: &str) -> Option<f32> {
    let mut sum = Sum {
        rest: text.trim_start(),
    };
    let value = sum.terms(0)?;
    (sum.rest.is_empty() && value.is_finite()).then_some(value)
}

/// How deep brackets and signs may be nested.
const MAX_DEPTH: u32 = 16;

struct Sum<'a> {
    /// What is left to read, without spaces in front.
    rest: &'a str,
}

impl Sum<'_> {
    fn accept(&mut self, sign: char) -> bool {
        self.rest.strip_prefix(sign).is_some_and(|rest| {
            self.rest = rest.trim_start();
            true
        })
    }

    fn terms(&mut self, depth: u32) -> Option<f32> {
        let mut value = self.factors(depth)?;
        loop {
            if self.accept('+') {
                value += self.factors(depth)?;
            } else if self.accept('-') {
                value -= self.factors(depth)?;
            } else {
                return Some(value);
            }
        }
    }

    fn factors(&mut self, depth: u32) -> Option<f32> {
        let mut value = self.single(depth)?;
        loop {
            if self.accept('*') {
                value *= self.single(depth)?;
            } else if self.accept('/') {
                value /= self.single(depth)?;
            } else {
                return Some(value);
            }
        }
    }

    fn single(&mut self, depth: u32) -> Option<f32> {
        if depth > MAX_DEPTH {
            return None;
        }
        if self.accept('(') {
            let value = self.terms(depth + 1)?;
            return self.accept(')').then_some(value);
        }
        if self.accept('-') {
            return self.single(depth + 1).map(|v| -v);
        }
        let end = self
            .rest
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | 'e')))
            .unwrap_or(self.rest.len());
        let (number, rest) = self.rest.split_at(end);
        self.rest = rest.trim_start();
        number.parse().ok()
    }
}
