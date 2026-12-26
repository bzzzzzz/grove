//! How much a ranking factor counts.

use crate::validation::ValidationError;

/// The weight of one of a heap's ranking factors: its influence on the ranking, relative to the other weights. `0`
/// turns it off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weight(u16);

impl Weight {
    pub const MAX: u16 = 100;
    /// The weight of each factor in a new heap.
    pub const DEFAULT: Self = Self(10);
    /// A weight that turns its factor off.
    pub const OFF: Self = Self(0);

    /// Takes any integer, so a negative or huge weight from a request is refused as out of range.
    pub fn parse(raw: i64) -> Result<Self, ValidationError> {
        u16::try_from(raw)
            .ok()
            .filter(|w| *w <= Self::MAX)
            .map(Self)
            .ok_or(ValidationError::WeightOutOfRange { max: Self::MAX })
    }

    pub const fn get(self) -> u16 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use googletest::prelude::*;

    use super::*;

    #[gtest]
    fn weights_above_the_maximum_are_refused() {
        expect_that!(Weight::parse(101), err(anything()));
        expect_that!(Weight::parse(100), ok(anything()));
    }
}
