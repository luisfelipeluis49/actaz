//! Amounts of the NFS-e preview, in cents (#439, #459, ADR 0086).

use serde::Serialize;

use crate::services::invoicing::irrf_rate_bps;

use super::contract::SplitAuthor;
use super::fee_split::FeeSplit;
use super::preview::InvoiceForNfse;

/// What the invoice asks for and what the client withholds, in cents.
#[derive(Clone, Debug, Serialize)]
pub struct PreviewAmounts {
    pub service_gross_cents: String,
    pub expense_excluded_cents: String,
    pub iss_cents: String,
    /// Always present, because the confirmation sends it back.
    pub irrf_cents: String,
    /// `false` when `irrf_cents` is zero only because a typed amount replaces the IRRF.
    pub irrf_calculated: bool,
    pub irrf_rate_bps: i32,
    pub csll_cents: String,
    pub csrf_cents: String,
    pub net_cents: String,
    /// `false` when `csll_cents` is zero only because the invoice is older than the rules ActaZ knows.
    pub contributions_calculated: bool,
    /// Federal taxes that a person typed. The note cannot carry them, so the invoice is refused.
    pub typed_withheld_cents: Option<String>,
}

impl From<&InvoiceForNfse> for PreviewAmounts {
    fn from(inv: &InvoiceForNfse) -> Self {
        Self {
            service_gross_cents: inv.gross_cents.to_string(),
            expense_excluded_cents: inv.expense_cents.to_string(),
            iss_cents: inv.iss_cents.to_string(),
            irrf_cents: inv.irrf_cents.to_string(),
            irrf_calculated: inv.irrf_calculated,
            irrf_rate_bps: irrf_rate_bps(inv.rule()),
            csll_cents: inv.csll_cents.to_string(),
            csrf_cents: inv.csrf_cents.to_string(),
            net_cents: (inv.gross_cents - inv.withheld_cents()).to_string(),
            contributions_calculated: inv.contributions_calculated,
            typed_withheld_cents: inv.typed_withheld_cents.map(|cents| cents.to_string()),
        }
    }
}

/// `FeeSplit` for the screen, in cents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FeeSplitView {
    pub service_cents: String,
    pub cbs_cents: String,
    pub ibs_cents: String,
    /// Total of the note.
    pub total_cents: String,
    /// Cents of the fee that no service value can reach; `0` for most amounts.
    pub shortfall_cents: String,
    /// The note has the whole fee as its total, and the authority may divide it with other amounts.
    pub divided_by_authority: bool,
}

impl FeeSplitView {
    pub(super) fn new(split: FeeSplit, author: SplitAuthor) -> Self {
        Self {
            service_cents: split.service_cents.to_string(),
            cbs_cents: split.cbs_cents.to_string(),
            ibs_cents: split.ibs_cents().to_string(),
            total_cents: author.note_total_cents(&split).to_string(),
            shortfall_cents: split.shortfall_cents().to_string(),
            divided_by_authority: author == SplitAuthor::Authority,
        }
    }
}
