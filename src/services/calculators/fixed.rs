//! Fixed-point arithmetic for the legal calculators (#69, ADR 0070).
//!
//! Money is `i64` cents. A rate is a [`Ratio`] in parts per million (1% = 10 000 ppm). Products are computed in `i128`
//! with checked operations, so an overflow is reported as an input error and never wraps or panics. Rounding is
//! half-up (`x.5` goes away from zero) and happens once per stored value.

use serde::Serialize;

/// One whole unit in parts per million.
pub const PPM: i128 = 1_000_000;
/// Scale of intermediate powers such as `(1 + i)^n`; `FACTOR_SCALE / PPM` converts a ppm rate to this scale.
pub const FACTOR_SCALE: i128 = 1_000_000_000_000;

/// A rate or share, stored as parts per million. `Ratio::from_ppm(1_000_000)` is 100%.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Ratio(i64);

impl Ratio {
    pub const ZERO: Self = Self(0);

    pub const fn from_ppm(ppm: i64) -> Self {
        Self(ppm)
    }

    pub const fn ppm(self) -> i64 {
        self.0
    }

    /// Parses a pt-BR percentage with at most four decimals: `"1,5"` is 1,5% and becomes 15 000 ppm.
    ///
    /// Only digits and one comma are accepted (an optional trailing `%` is tolerated). Signs, dots, empty input and
    /// more than four decimals return `None`, so the caller can report one clear format error.
    pub fn parse_percent(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_suffix('%').unwrap_or(text).trim();
        let (int_part, frac_part) = match text.split_once(',') {
            Some((int_part, frac_part)) => (int_part, frac_part),
            None => (text, ""),
        };
        if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if frac_part.len() > 4 || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let whole: i64 = int_part.parse().ok()?;
        let mut frac: i64 = if frac_part.is_empty() {
            0
        } else {
            frac_part.parse().ok()?
        };
        for _ in frac_part.len()..4 {
            frac *= 10;
        }
        // One percent is 10 000 ppm, so each of the four decimals is one ppm.
        whole.checked_mul(10_000)?.checked_add(frac).map(Self)
    }
}

/// `round_half_up(numerator / denominator)` for a non-negative numerator and a positive denominator.
///
/// Computed as `floor((2n + d) / 2d)`, which sends an exact `.5` upwards. `None` on overflow or invalid operands.
pub fn div_round(numerator: i128, denominator: i128) -> Option<i128> {
    if numerator < 0 || denominator <= 0 {
        return None;
    }
    let doubled = numerator.checked_mul(2)?.checked_add(denominator)?;
    doubled.checked_div(denominator.checked_mul(2)?)
}

/// `cents × ppm / 1 000 000`, rounded half-up. Used for shares of an amount and for index multipliers.
pub fn portion_cents(cents: i64, ppm: i128) -> Option<i64> {
    let value = div_round(i128::from(cents).checked_mul(ppm)?, PPM)?;
    i64::try_from(value).ok()
}

/// `(1 + ratio)^exp` as a fixed-point number in [`FACTOR_SCALE`] units, rounding half-up at each multiplication.
/// `None` when the result does not fit in `i128`, which is reported to the user as an out-of-range input.
pub fn growth_factor(ratio: Ratio, exp: u32) -> Option<i128> {
    let base = FACTOR_SCALE + i128::from(ratio.ppm()) * (FACTOR_SCALE / PPM);
    let mut acc = FACTOR_SCALE;
    for _ in 0..exp {
        acc = div_round(acc.checked_mul(base)?, FACTOR_SCALE)?;
    }
    Some(acc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pt_br_percentages_into_ppm() {
        assert_eq!(Ratio::parse_percent("1,5"), Some(Ratio::from_ppm(15_000)));
        assert_eq!(Ratio::parse_percent("1%"), Some(Ratio::from_ppm(10_000)));
        assert_eq!(Ratio::parse_percent("0,0001"), Some(Ratio::from_ppm(1)));
        assert_eq!(Ratio::parse_percent("100"), Some(Ratio::from_ppm(1_000_000)));
        assert_eq!(Ratio::parse_percent("2,5"), Some(Ratio::from_ppm(25_000)));
    }

    #[test]
    fn rejects_malformed_percentages() {
        for bad in ["", "-1", "1.5", "1,00001", "1,2,3", "abc", ",5", "+1"] {
            assert_eq!(Ratio::parse_percent(bad), None, "{bad:?} must be rejected");
        }
    }

    #[test]
    fn rounds_exact_half_up_and_below() {
        assert_eq!(div_round(1, 2), Some(1)); // 0.5 -> 1
        assert_eq!(div_round(3, 2), Some(2)); // 1.5 -> 2
        assert_eq!(div_round(1, 3), Some(0)); // 0.333 -> 0
        assert_eq!(div_round(2, 3), Some(1)); // 0.667 -> 1
        assert_eq!(div_round(-1, 2), None);
        assert_eq!(div_round(1, 0), None);
    }

    #[test]
    fn portion_of_cents_rounds_half_up() {
        // 50 cents at 1% is 0.5 cent, which rounds to 1 cent.
        assert_eq!(portion_cents(50, 10_000), Some(1));
        // 49 cents at 1% is 0.49 cent, which rounds to 0.
        assert_eq!(portion_cents(49, 10_000), Some(0));
    }

    #[test]
    fn growth_factor_is_exact_for_simple_powers() {
        // 1% for two months is 1.0201.
        assert_eq!(growth_factor(Ratio::from_ppm(10_000), 2), Some(1_020_100_000_000));
        assert_eq!(growth_factor(Ratio::from_ppm(10_000), 0), Some(FACTOR_SCALE));
    }

    #[test]
    fn growth_factor_reports_overflow_instead_of_wrapping() {
        assert_eq!(growth_factor(Ratio::from_ppm(1_000_000), 360), None);
    }
}
