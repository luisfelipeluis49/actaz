//! How one agreed fee is taxed. The invoice and the note both ask here, so they never disagree (#473, ADR 0086).

use crate::services::invoicing::round_bps;

use super::fee_split::{SplitRules, split_fee};
use super::settings::FirmNfseSettings;
use super::tax_rates::rates_on;
use super::tax_rules::usable_reduction_bps;
use super::tax_start::TaxStart;

/// Highest ISS rate (LC 116/2003, art. 8, II), which is also the highest the national system applies (E1300), in
/// basis points.
pub(crate) const MAX_ISS_RATE_BPS: i32 = 500;

/// Everything that decides the taxes of a fee of a firm outside Simples.
#[derive(Clone, Copy)]
pub(crate) struct FeeFacts<'a> {
    pub settings: &'a FirmNfseSettings,
    /// The firm pays ISS per professional, so none belongs to this fee.
    pub fixed_iss: bool,
    /// `tpEnteGov` when the client is a public-law body.
    pub public_level: Option<&'a str>,
    /// First day of the month of the service (`YYYY-MM-DD`).
    pub competence_date: &'a str,
    pub start: TaxStart,
}

/// What a person has to answer before the fee can be taxed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MissingAnswer {
    IssRate,
    Reduction,
    YearRates,
}

impl<'a> FeeFacts<'a> {
    pub(crate) fn split_rules(&self) -> Result<SplitRules<'a>, MissingAnswer> {
        let iss_rate_bps = match self.fixed_iss {
            true => None,
            false => Some(usable_iss_rate(self.settings).ok_or(MissingAnswer::IssRate)?),
        };
        Ok(SplitRules {
            rates: rates_on(self.competence_date).ok_or(MissingAnswer::YearRates)?,
            iss_rate_bps,
            reduction_bps: usable_reduction_bps(self.settings).ok_or(MissingAnswer::Reduction)?,
            public_level: self.public_level,
        })
    }

    /// ISS the client withholds from `fee_cents`. The national note calculates ISS on the service value (E1289), so
    /// from the start of CBS and IBS those two are no longer in its base.
    // TODO(legal): the Constitution (arts. 156-A §1 IX and 195 §17) takes CBS and IBS out of the base of other taxes
    // but does not name ISS, and some cities want them inside it. São Paulo calculates the ISS of the note by itself and
    // may arrive at another amount than the one withheld here (ADR 0086, "The ISS base is open").
    pub(crate) fn withheld_iss(&self, fee_cents: i64) -> Result<i64, MissingAnswer> {
        let rate = usable_iss_rate(self.settings).ok_or(MissingAnswer::IssRate)?;
        if !self.start.covers(self.competence_date) {
            return Ok(round_bps(fee_cents, rate));
        }
        Ok(split_fee(fee_cents, &self.split_rules()?).iss_cents)
    }
}

/// The city's rate as the split can use it.
pub(crate) fn usable_iss_rate(settings: &FirmNfseSettings) -> Option<i32> {
    settings.iss_rate_bps.filter(|bps| (1..=MAX_ISS_RATE_BPS).contains(bps))
}
