//! The firm's own PIS and COFINS on a fee, and the base they are applied to (#459, ADR 0086). Shared by every
//! authority; never the tax the client withholds.

use serde::{Deserialize, Serialize};

use crate::services::invoicing::round_bps;

/// What the firm takes out of the fee before PIS and COFINS. The firm chooses it with its accountant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnTaxBase {
    /// The full fee. ActaZ invoices have no unconditional discount to take out.
    Conservadora,
    /// The fee less ISS, the exclusion under discussion in Tema 118 of the STF.
    #[serde(rename = "tema_118")]
    Tema118,
}

impl OwnTaxBase {
    pub const fn as_db(self) -> &'static str {
        match self {
            Self::Conservadora => "conservadora",
            Self::Tema118 => "tema_118",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [Self::Conservadora, Self::Tema118]
            .into_iter()
            .find(|base| base.as_db() == value)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OwnTaxInput {
    pub gross_cents: i64,
    pub withheld_iss_cents: i64,
    pub iss_rate_bps: Option<i32>,
    pub fixed_iss: bool,
    pub base: OwnTaxBase,
    pub pis_rate_bps: i32,
    pub cofins_rate_bps: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnTaxes {
    pub base_cents: i64,
    pub pis_rate_bps: i32,
    pub cofins_rate_bps: i32,
    pub pis_cents: i64,
    pub cofins_cents: i64,
}

/// `None` when the base needs an ISS rate the firm has not entered: deducting nothing would be a wrong base.
pub fn own_taxes(input: &OwnTaxInput) -> Option<OwnTaxes> {
    let base_cents = (input.gross_cents - deducted_iss(input)?).max(0);
    Some(OwnTaxes {
        base_cents,
        pis_rate_bps: input.pis_rate_bps,
        cofins_rate_bps: input.cofins_rate_bps,
        pis_cents: half_even_bps(base_cents, input.pis_rate_bps),
        cofins_cents: half_even_bps(base_cents, input.cofins_rate_bps),
    })
}

fn deducted_iss(input: &OwnTaxInput) -> Option<i64> {
    // TODO(legal): fixed ISS is not charged per fee, so nothing is deducted for it.
    if input.base == OwnTaxBase::Conservadora || input.fixed_iss {
        return Some(0);
    }
    if input.withheld_iss_cents > 0 {
        return Some(input.withheld_iss_cents);
    }
    let rate = input.iss_rate_bps.filter(|bps| *bps > 0)?;
    Some(round_bps(input.gross_cents, rate))
}

/// Rounds half to even, as NT SE/CGNFS-e nº 007 prescribes for PIS and COFINS.
fn half_even_bps(cents: i64, bps: i32) -> i64 {
    let product = i128::from(cents) * i128::from(bps);
    let (whole, rest) = (product.div_euclid(10_000), product.rem_euclid(10_000));
    let up = rest > 5_000 || (rest == 5_000 && whole % 2 != 0);
    (whole + i128::from(up)) as i64
}

#[cfg(test)]
mod tests {
    use super::{OwnTaxBase, OwnTaxInput, half_even_bps, own_taxes};

    fn input(base: OwnTaxBase) -> OwnTaxInput {
        OwnTaxInput {
            gross_cents: 100_000,
            withheld_iss_cents: 0,
            iss_rate_bps: Some(500),
            fixed_iss: false,
            base,
            pis_rate_bps: 65,
            cofins_rate_bps: 300,
        }
    }

    #[test]
    fn a_half_cent_goes_to_the_even_cent() {
        assert_eq!(half_even_bps(100, 50), 0);
        assert_eq!(half_even_bps(300, 50), 2);
        assert_eq!(half_even_bps(100, 51), 1);
        assert_eq!(half_even_bps(100_000, 65), 650);
    }

    #[test]
    fn each_base_takes_out_only_what_it_says() {
        let full = own_taxes(&input(OwnTaxBase::Conservadora)).expect("full base");
        assert_eq!(
            (full.base_cents, full.pis_cents, full.cofins_cents),
            (100_000, 650, 3_000)
        );
        let less_iss = own_taxes(&input(OwnTaxBase::Tema118)).expect("base less ISS");
        // 95,000 at 0.65% is 617.5: the even cent is 618.
        assert_eq!(
            (less_iss.base_cents, less_iss.pis_cents, less_iss.cofins_cents),
            (95_000, 618, 2_850)
        );
        let withheld = own_taxes(&OwnTaxInput {
            withheld_iss_cents: 2_000,
            iss_rate_bps: None,
            ..input(OwnTaxBase::Tema118)
        })
        .expect("base less the withheld ISS");
        assert_eq!(withheld.base_cents, 98_000);
        let fixed = own_taxes(&OwnTaxInput {
            fixed_iss: true,
            iss_rate_bps: None,
            ..input(OwnTaxBase::Tema118)
        })
        .expect("full base");
        assert_eq!(fixed.base_cents, 100_000);
    }

    #[test]
    fn an_unknown_iss_rate_is_never_read_as_no_iss() {
        for iss_rate_bps in [None, Some(0)] {
            let unknown = |base| OwnTaxInput {
                iss_rate_bps,
                ..input(base)
            };
            assert_eq!(own_taxes(&unknown(OwnTaxBase::Tema118)), None);
            assert!(own_taxes(&unknown(OwnTaxBase::Conservadora)).is_some());
        }
    }
}
