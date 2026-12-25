//! What a draft invoice would withhold if it were issued today (#72).

use laravel::db;
use serde::Serialize;

use super::typed_withholding::{TypedAmount, TypedField, typed_field};
use super::withholding::{draft_gross_tx, load_parties};
use super::{TaxedFee, Withholding, payer_public_body_tx, withholding_for};
use crate::services::nfse::{self, TaxStart};

/// Read-only withholding preview of a draft invoice, as it would be issued today (#72). Changes nothing.
pub async fn preview_withholding(firm_id: i64, invoice_id: i64) -> laravel::Result<Option<WithholdingPreview>> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let start = nfse::tax_start().await?;
    db::transaction(async |tx| {
        let Some((client_contact_id, competence_month, public_body_payer, cents, kind)) = tx
            .query(
                "SELECT client_contact_id,competence_month::text,public_body_payer,typed_withheld_cents,typed_withheld_kind FROM invoices
                 WHERE firm_id=$1 AND id=$2 AND status='rascunho'",
            )
            .bind(firm_id)
            .bind(invoice_id)
            .select_one_as::<(i64, String, bool, Option<i64>, Option<String>)>()
            .await?
        else {
            return Ok(None);
        };
        let fee = TaxedFee {
            firm_id,
            client_contact_id,
            gross_cents: draft_gross_tx(tx, firm_id, invoice_id).await?,
            competence_month: &competence_month,
            issued_on: &today,
            public_body_payer,
            typed: TypedAmount::from_stored(cents, kind.as_deref()),
        };
        let resolved_public_body = payer_public_body_tx(tx, firm_id, client_contact_id, public_body_payer).await?;
        let (firm, payer) = load_parties(tx, &fee).await?;
        let field = typed_field(&firm, payer.as_ref(), &fee);
        let tax = withholding_for(tx, &fee).await?;
        Ok(Some(WithholdingPreview {
            typed_field: shown_field(field, &fee, start),
            typed_withheld_cents: cents.map(|cents| cents.to_string()),
            ..WithholdingPreview::new(&fee, tax, start, resolved_public_body)
        }))
    })
    .await
}

/// Which text the field of the typed amount has; `None` hides it. After the new rules start, a company's invoice can
/// still carry the date of an earlier month, so the field stays while the services are from before them. A stored
/// amount always shows, because it must be erased when it no longer applies.
fn shown_field(field: Option<TypedField>, fee: &TaxedFee<'_>, start: TaxStart) -> Option<&'static str> {
    let ended = start.covers(fee.issued_on) && start.covers(fee.competence_month);
    match field.filter(|field| *field != TypedField::Contributions || !ended) {
        Some(field) => Some(field.code()),
        None => fee.typed.map(|_| "nao_se_aplica"),
    }
}

#[derive(Debug, Default, Serialize)]
pub struct WithholdingPreview {
    pub gross_cents: String,
    /// `None` when a typed amount replaces it.
    pub irrf_cents: Option<String>,
    /// `None` when it is not calculated.
    pub csll_cents: Option<String>,
    pub iss_cents: Option<String>,
    pub net_cents: Option<String>,
    /// What must be answered before this draft can be issued.
    pub missing_answer: Option<String>,
    /// First day from which PIS, COFINS and CSLL are calculated, when that is still to come (`YYYY-MM-DD`).
    pub contributions_from: Option<String>,
    /// True when the draft checkbox is ticked or the client's stored `public_body_level` names a government.
    pub public_body_payer: bool,
    /// What a typed amount would stand for on this draft; `None` when there is nothing to type.
    pub typed_field: Option<&'static str>,
    /// Federal taxes that the client withholds, typed by a person. `None` when nobody typed them; zero is an answer.
    pub typed_withheld_cents: Option<String>,
}

impl WithholdingPreview {
    fn new(fee: &TaxedFee<'_>, tax: Result<Withholding, String>, start: TaxStart, public_body_payer: bool) -> Self {
        let gross = fee.gross_cents.to_string();
        match tax {
            Err(missing) => Self {
                gross_cents: gross,
                missing_answer: Some(missing),
                public_body_payer,
                ..Self::default()
            },
            Ok(tax) => Self {
                gross_cents: gross,
                irrf_cents: tax.irrf_calculated.then(|| tax.irrf_cents.to_string()),
                csll_cents: tax.contributions_calculated.then(|| tax.csll_cents.to_string()),
                iss_cents: Some(tax.iss_cents.to_string()),
                net_cents: Some((fee.gross_cents - tax.total_cents()).to_string()),
                contributions_from: (!tax.contributions_calculated && !start.covers(fee.issued_on))
                    .then(|| start.date().to_owned()),
                public_body_payer,
                ..Self::default()
            },
        }
    }
}
