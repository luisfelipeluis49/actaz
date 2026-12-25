//! What a draft invoice would withhold if it were issued today (#72).

use laravel::db;
use serde::Serialize;

use super::public_body::{irrf_rate_bps, rule_notes};
use super::typed_withholding::{TypedAmount, TypedField, typed_field};
use super::withholding::{FirmFiscal, PayerFiscal, draft_totals_tx, load_parties};
use super::{TaxedFee, Withholding, withholding_for};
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
        let (gross_cents, expense_cents) = draft_totals_tx(tx, firm_id, invoice_id).await?;
        let fee = TaxedFee {
            firm_id,
            client_contact_id,
            gross_cents,
            competence_month: &competence_month,
            issued_on: &today,
            public_body_payer,
            typed: TypedAmount::from_stored(cents, kind.as_deref()),
        };
        preview_tx(tx, &fee, expense_cents, start).await.map(Some)
    })
    .await
}

async fn preview_tx(
    tx: &mut db::Transaction<'_>,
    fee: &TaxedFee<'_>,
    expense_cents: i64,
    start: TaxStart,
) -> laravel::Result<WithholdingPreview> {
    let (firm, payer) = load_parties(tx, fee).await?;
    let field = typed_field(&firm, payer.as_ref(), fee);
    let own_rates = payer
        .as_ref()
        .is_some_and(|payer| payer.has_own_rates(fee.public_body_payer));
    let asks_payer = asks_payer(&firm, payer.as_ref(), fee, own_rates);
    let tax = withholding_for(tx, fee).await?;
    Ok(WithholdingPreview {
        typed_field: shown_field(field, fee, start),
        typed_withheld_cents: fee.typed.map(|typed| typed.cents.to_string()),
        asks_payer,
        payer: payer.map(PayerView::from).unwrap_or_default(),
        ..WithholdingPreview::new(fee, tax, start, (own_rates, expense_cents))
    })
}

/// Nobody withholds IRRF or CSLL from a firm in Simples, and an autonomous lawyer's receipt has other taxes.
fn asks_payer(firm: &FirmFiscal, payer: Option<&PayerFiscal>, fee: &TaxedFee<'_>, own_rates: bool) -> bool {
    let withheld_from = firm.legal_form != "autonomo_pf" && firm.tax_regime != "simples_nacional";
    let withholds = own_rates || payer.is_some_and(|payer| payer.is_company);
    withheld_from && withholds && fee.gross_cents > 0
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
    /// True when the payer has rates of its own: the draft checkbox is ticked, or the client's answers name a
    /// government or a company of the Union.
    pub public_body_payer: bool,
    /// What a person must know about the rule of such a payer. Empty when ActaZ did not calculate by it.
    pub withholding_notes: Vec<&'static str>,
    /// Rate of `irrf_cents`.
    pub irrf_rate_bps: i32,
    /// Whether who pays changes the withholding of this draft.
    pub asks_payer: bool,
    pub payer: PayerView,
    /// What a typed amount would stand for on this draft; `None` when there is nothing to type.
    pub typed_field: Option<&'static str>,
    /// Federal taxes that the client withholds, typed by a person. `None` when nobody typed them; zero is an answer.
    pub typed_withheld_cents: Option<String>,
}

/// The stored answers about who pays, for the form of the draft.
#[derive(Debug, Default, Serialize)]
pub struct PayerView {
    pub has_cnpj: bool,
    /// Changes with every save of the client's document or answers; an answer is refused when it is not the stored one.
    pub revision: Option<String>,
    pub public_body_level: Option<String>,
    pub federal_state_company: Option<bool>,
    pub csll_agreement: Option<bool>,
}

impl From<PayerFiscal> for PayerView {
    fn from(payer: PayerFiscal) -> Self {
        Self {
            has_cnpj: payer.has_cnpj,
            revision: payer.revision,
            public_body_level: payer.public_body_level,
            federal_state_company: payer.federal_state_company,
            csll_agreement: payer.csll_agreement,
        }
    }
}

impl WithholdingPreview {
    fn new(
        fee: &TaxedFee<'_>,
        tax: Result<Withholding, String>,
        start: TaxStart,
        (public_body_payer, expense_cents): (bool, i64),
    ) -> Self {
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
                withholding_notes: rule_notes(tax.rule, (tax.irrf_cents, tax.csll_cents), expense_cents),
                irrf_rate_bps: irrf_rate_bps(tax.rule),
                ..Self::default()
            },
        }
    }
}
