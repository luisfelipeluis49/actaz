//! What the national DPS carries beyond the invoice: the split of the fee, approximate total taxes, government
//! purchase and client address (#459, ADR 0086). The preview, the refusals and the XML all read the same values from
//! here.

use crate::models::deadline_workflow::invalid;

use super::client_details::ClientAddress;
use super::contract::{ClientQuestions, EmissionCheck};
use super::fee_split::{FeeSplit, SplitRules, split_fee};
use super::settings::FirmNfseSettings;
use super::tax_rates::rates_on;
use super::tax_rules::usable_reduction_bps;
use super::xml::{TakerData, is_access_key};

/// ActaZ issues national notes only from this day on, under the definitive IBS/CBS rules (LC 214/2025, arts. 344-348).
pub(super) const FIRST_NOTE_DATE: &str = "2027-01-01";

/// Highest ISS rate the national system applies (E1300), in basis points.
const MAX_ISS_RATE_BPS: i32 = 500;

/// Approximate total taxes per government (Lei 12.741/2012), in basis points: `pTotTribFed`, `pTotTribEst` and
/// `pTotTribMun`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApproximateTaxes {
    pub federal_bps: i32,
    pub state_bps: i32,
    pub city_bps: i32,
}

/// `tpOper` of a sale to a public-law body, chosen by a person for each note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GovernmentPurchase {
    kind: String,
    reference_key: Option<String>,
}

impl GovernmentPurchase {
    /// `None` when the form sent no answer. Kinds 2 and 3 need the key of the earlier note (E0905), and the others
    /// must go without it (E0906).
    pub fn parse(kind: Option<&str>, reference_key: Option<&str>) -> laravel::Result<Option<Self>> {
        let Some(kind) = kind.map(str::trim).filter(|v| !v.is_empty()) else {
            return Ok(None);
        };
        let key: String = reference_key
            .unwrap_or_default()
            .split_whitespace()
            .collect::<String>()
            .to_ascii_uppercase();
        let reference_key = match kind {
            "1" | "4" | "5" => None,
            "2" | "3" if is_access_key(&key) => Some(key),
            "2" | "3" => {
                return Err(invalid(
                    "purchase_reference",
                    "Informe a chave de acesso da nota anterior, com 50 caracteres.",
                ));
            }
            _ => {
                return Err(invalid(
                    "purchase_kind",
                    "Selecione como o pagamento e o serviço se relacionam.",
                ));
            }
        };
        Ok(Some(Self {
            kind: kind.to_owned(),
            reference_key,
        }))
    }
}

/// The government purchase as the note carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicSale {
    /// `tpEnteGov`.
    pub level: String,
    /// `tpOper`.
    pub kind: String,
    /// `refNFSe`.
    pub reference_key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NationalFields {
    /// `None` while an answer that decides the taxes is missing.
    pub split: Option<FeeSplit>,
    pub approximate: Option<ApproximateTaxes>,
    pub public_sale: Option<PublicSale>,
    pub taker_address: Option<ClientAddress>,
}

pub(super) fn national_fields(check: &EmissionCheck<'_>) -> NationalFields {
    let public_sale = check.purchase.and_then(|purchase| {
        Some(PublicSale {
            level: public_body_level(check)?.to_owned(),
            kind: purchase.kind.clone(),
            reference_key: purchase.reference_key.clone(),
        })
    });
    NationalFields {
        split: national_split(check),
        approximate: approximate_taxes(check),
        public_sale: public_sale.filter(|_| sends_ibscbs(check)),
        taker_address: check
            .taker
            .filter(|_| needs_address(check))
            .and_then(|taker| taker.address.clone()),
    }
}

pub(super) fn is_simples(check: &EmissionCheck<'_>) -> bool {
    check.settings.op_simp_nac.as_deref() == Some("3")
}

pub(super) fn is_outside_simples(check: &EmissionCheck<'_>) -> bool {
    check.settings.op_simp_nac.as_deref() == Some("1")
}

pub(super) fn sends_ibscbs(check: &EmissionCheck<'_>) -> bool {
    is_outside_simples(check) && check.settings.ibscbs_classification().is_some()
}

/// The city's rate as the split can use it.
pub(super) fn usable_iss_rate(settings: &FirmNfseSettings) -> Option<i32> {
    settings.iss_rate_bps.filter(|bps| (1..=MAX_ISS_RATE_BPS).contains(bps))
}

/// The fee of the invoice as service value, CBS and IBS. The refusals ask for what is missing.
pub(super) fn national_split(check: &EmissionCheck<'_>) -> Option<FeeSplit> {
    if !is_outside_simples(check) || check.competence_date < FIRST_NOTE_DATE {
        return None;
    }
    let iss_rate_bps = match check.fixed_iss {
        true => None,
        false => Some(usable_iss_rate(check.settings)?),
    };
    let rules = SplitRules {
        rates: rates_on(check.competence_date)?,
        iss_rate_bps,
        reduction_bps: usable_reduction_bps(check.settings)?,
        public_level: public_body_level(check),
    };
    Some(split_fee(check.service_gross_cents, &rules))
}

fn approximate_taxes(check: &EmissionCheck<'_>) -> Option<ApproximateTaxes> {
    let rules = &check.settings.tax_rules;
    Some(ApproximateTaxes {
        federal_bps: rules.approx_federal_bps?,
        state_bps: rules.approx_state_bps?,
        city_bps: rules.approx_city_bps?,
    })
}

/// The client's national address is mandatory when ISS is withheld (E0241), and when IBS/CBS is sent with an operation
/// whose place is the client's address (E0239, E0243; Anexo VII v1.03).
pub(super) fn needs_address(check: &EmissionCheck<'_>) -> bool {
    let placed_at_client = check.settings.ibscbs_classification().is_some_and(|codes| {
        codes.c_ind_op.starts_with("10") || matches!(codes.c_ind_op.as_str(), "010103" | "010106")
    });
    (sends_ibscbs(check) && placed_at_client) || (check.withheld.iss_cents > 0 && !check.fixed_iss)
}

/// `1` Union, `2` state, `3` Federal District, `4` city; `None` for every other client.
pub(super) fn public_body_level<'a>(check: &EmissionCheck<'a>) -> Option<&'a str> {
    check.taker.and_then(TakerData::public_level)
}

pub(super) fn national_questions(check: &EmissionCheck<'_>) -> ClientQuestions {
    ClientQuestions {
        address: needs_address(check),
        personal_use: false,
        public_body: sends_ibscbs(check) && check.taker.is_some_and(TakerData::is_company),
        purchase: sends_ibscbs(check) && public_body_level(check).is_some(),
    }
}
