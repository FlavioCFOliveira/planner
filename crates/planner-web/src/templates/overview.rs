//! What the totals of the project Overview page need to be drawn (FR-VIEW-116…121; architecture.md,
//! Overview page).
//!
//! The numbers are those of the business layer: these types write one of them with its decimal and
//! turn another one into a place on the donut. Each is a [`fmt::Display`], so the render keeps its
//! single allocation (testing.md T9).

use std::fmt;

/// A number of tenths, written with one decimal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tenths(u32);

/// `n` tenths, for a template.
#[must_use]
pub const fn tenths(n: &u32) -> Tenths {
    Tenths(*n)
}

impl fmt::Display for Tenths {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0 / 10, self.0 % 10)
    }
}

/// A place on a circle, in degrees from its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn(u32);

/// The [`Turn`] of `start` thousandths of the circle, for a template.
#[must_use]
pub const fn turn(start: &u32) -> Turn {
    Turn(*start)
}

impl fmt::Display for Turn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.1}", f64::from(self.0) * 360.0 / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{tenths, turn};

    #[test]
    fn tenths_have_one_decimal() {
        for (n, text) in [(0, "0.0"), (7, "0.7"), (10, "1.0"), (123, "12.3")] {
            assert_eq!(tenths(&n).to_string(), text);
        }
    }

    #[test]
    fn a_turn_is_the_start_of_the_slice_in_degrees() {
        for (start, text) in [(0, "0.0"), (42, "15.1"), (250, "90.0"), (958, "344.9")] {
            assert_eq!(turn(&start).to_string(), text);
        }
    }
}
