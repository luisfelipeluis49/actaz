//! What the national DPS carries beyond the invoice: own PIS and COFINS, approximate total taxes, government purchase
//! and client address (#459, ADR 0086). The preview, the refusals and the XML all read the same values from here.

use crate::models::deadline_workflow::invalid;

use super::client_details::ClientAddress;
use super::contract::{ClientQuestions, EmissionCheck};
use super::own_taxes::{OwnTaxInput, OwnTaxes, own_taxes};
use super::xml::{TakerData, is_access_key};

/// First day of the definitive IBS/CBS rules: PIS and COFINS end, and Simples firms join (LC 214/2025, arts. 344-348).
pub(super) const FIRST_2027_DATE: &str = "2027-01-01";
/// The IBS/CBS group is refused for an earlier competence (E0850).
pub(super) const FIRST_IBSCBS_DATE: &str = "2026-01-01";

/// Approximate total taxes (Lei 12.741/2012), in basis points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApproximateTaxes {
    /// The effective rate of a Simples firm (`pTotTribSN`).
    Simples { rate_bps: i32 },
    /// Shares per government (`pTotTribFed`, `pTotTribEst`, `pTotTribMun`).
    Shares {
        federal_bps: i32,
        state_bps: i32,
        city_bps: i32,
    },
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
    pub own_taxes: Option<OwnTaxes>,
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
        own_taxes: national_own_taxes(check),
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
    is_outside_simples(check)
        && check.competence_date >= FIRST_IBSCBS_DATE
        && check.settings.ibscbs_classification().is_some()
}

/// Own PIS and COFINS exist up to the last competence of 2026 (E0694, E0696, E1530). `None` while the firm has not
/// answered; the refusals ask for what is missing.
fn national_own_taxes(check: &EmissionCheck<'_>) -> Option<OwnTaxes> {
    if !is_outside_simples(check) || check.competence_date >= FIRST_2027_DATE {
        return None;
    }
    let settings = check.settings;
    own_taxes(&OwnTaxInput {
        gross_cents: check.service_gross_cents,
        withheld_iss_cents: check.withheld.iss_cents,
        iss_rate_bps: settings.iss_rate_bps,
        fixed_iss: check.fixed_iss,
        base: settings.tax_rules.own_tax_base?,
        pis_rate_bps: settings.own_pis_rate_bps.filter(|bps| *bps > 0)?,
        cofins_rate_bps: settings.own_cofins_rate_bps.filter(|bps| *bps > 0)?,
    })
}

fn approximate_taxes(check: &EmissionCheck<'_>) -> Option<ApproximateTaxes> {
    let rules = &check.settings.tax_rules;
    if is_simples(check) {
        let valid_month = rules.simples_effective_rate_month.as_deref() == check.competence_date.get(..7);
        return rules
            .simples_effective_rate_bps
            .filter(|_| valid_month)
            .map(|rate_bps| ApproximateTaxes::Simples { rate_bps });
    }
    Some(ApproximateTaxes::Shares {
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
    let company = check.taker.is_some_and(|taker| taker.document_kind == "cnpj");
    ClientQuestions {
        address: needs_address(check),
        personal_use: false,
        public_body: company && sends_ibscbs(check),
        purchase: sends_ibscbs(check) && public_body_level(check).is_some(),
    }
}
