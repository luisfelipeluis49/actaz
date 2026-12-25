//! The federal tax that the client withholds and ActaZ does not calculate, typed by a person (#485, ADR 0039).
//!
//! ActaZ never suggests an amount or a rate here, and the amount never goes into a column of a calculated tax.

use laravel::db::{self, Transaction};
use serde_json::json;

use super::withholding::{FirmFiscal, PayerFiscal, draft_gross_tx, load_parties};
use super::{TaxedFee, Withholding, audit_tx, field_error, is_public_body_payer, lock_firm, withholding_for};
use crate::services::finance::parse_brl_cents;
use crate::services::nfse::TaxStart;

const FIELD: &str = "typed_withheld_brl";
const NOT_FOR_THIS_INVOICE: &str = "O valor retido digitado não se aplica a esta fatura: ele só vale quando um cliente pessoa jurídica ou órgão público paga honorários a um escritório fora do Simples Nacional. Apague o valor no rascunho.";
const ABOVE_FEE: &str = "O valor retido digitado, somado às outras retenções, é maior que os honorários da fatura. Corrija o valor no rascunho.";

/// What the typed amount stands for, which depends on who pays and on who receives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TypedField {
    /// A company, before the new rules: PIS, COFINS and CSLL. The IRRF is still calculated.
    Contributions,
    /// A public body has its own rates. The typed amount replaces the calculated IRRF and CSLL.
    PublicBody,
    /// An autonomous lawyer's receipt: the client calculates and withholds IRPF and INSS.
    Receipt,
}

impl TypedField {
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::Contributions => "contribuicoes",
            Self::PublicBody => "orgao_publico",
            Self::Receipt => "recibo",
        }
    }
}

/// Whether this fee can have a typed amount on some issue date. `None` when nobody withholds a federal tax from it.
pub(super) fn typed_field(firm: &FirmFiscal, payer: Option<&PayerFiscal>, fee: &TaxedFee<'_>) -> Option<TypedField> {
    let payer = payer.filter(|_| fee.gross_cents > 0 && firm.tax_regime != "simples_nacional")?;
    let public_body = is_public_body_payer(fee.public_body_payer, payer.public_body_level.as_deref());
    if firm.legal_form == "autonomo_pf" {
        return (public_body || payer.is_company).then_some(TypedField::Receipt);
    }
    if public_body {
        return Some(TypedField::PublicBody);
    }
    payer.is_company.then_some(TypedField::Contributions)
}

/// Why an invoice of this date cannot keep its typed amount. It is never dropped in silence: a person typed it.
pub(super) fn typed_refusal(field: Option<TypedField>, issued_on: &str, start: TaxStart) -> Option<String> {
    match field {
        None => Some(NOT_FOR_THIS_INVOICE.to_owned()),
        Some(TypedField::Contributions) if start.covers(issued_on) => Some(format!(
            "O valor retido digitado só vale em faturas emitidas antes de {}. A partir desse dia o ActaZ calcula a retenção deste cliente. Apague o valor no rascunho para emitir.",
            start.br()
        )),
        Some(_) => None,
    }
}

/// Puts the typed amount beside what ActaZ calculated, or in its place.
pub(super) fn with_typed_amount(
    calculated: Withholding,
    field: Option<TypedField>,
    typed_cents: i64,
    gross_cents: i64,
) -> Result<Withholding, String> {
    let keeps_irrf = field == Some(TypedField::Contributions);
    let tax = Withholding {
        irrf_cents: if keeps_irrf { calculated.irrf_cents } else { 0 },
        irrf_calculated: keeps_irrf,
        csll_cents: 0,
        contributions_calculated: false,
        typed_cents: Some(typed_cents),
        ..calculated
    };
    if typed_cents > gross_cents || tax.total_cents() > gross_cents {
        return Err(ABOVE_FEE.to_owned());
    }
    Ok(tax)
}

/// Saves the amount typed on a draft. Empty means that nobody answered; zero is an answer.
pub async fn set_typed_withholding(
    firm_id: i64,
    invoice_id: i64,
    typed_brl: Option<&str>,
    actor_id: i64,
) -> laravel::Result<()> {
    let typed_cents = parse_typed_amount(typed_brl)?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let (client_contact_id, competence_month, public_body_payer, previous) = tx
            .query(
                "SELECT client_contact_id,competence_month::text,public_body_payer,typed_withheld_cents FROM invoices
                 WHERE firm_id=$1 AND id=$2 AND status='rascunho' FOR UPDATE",
            )
            .bind(firm_id)
            .bind(invoice_id)
            .select_one_as::<(i64, String, bool, Option<i64>)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let fee = TaxedFee {
            firm_id,
            client_contact_id,
            gross_cents: draft_gross_tx(tx, firm_id, invoice_id).await?,
            competence_month: &competence_month,
            issued_on: &today,
            public_body_payer,
            typed_cents: None,
        };
        if let Some(cents) = typed_cents {
            ensure_acceptable_tx(tx, &fee, cents).await?;
        }
        if typed_cents == previous {
            return Ok(());
        }
        store_tx(tx, (firm_id, invoice_id, actor_id), previous, typed_cents).await
    })
    .await
}

fn parse_typed_amount(typed_brl: Option<&str>) -> laravel::Result<Option<i64>> {
    let Some(typed) = typed_brl.map(str::trim).filter(|typed| !typed.is_empty()) else {
        return Ok(None);
    };
    parse_brl_cents(typed).map(Some).ok_or_else(|| {
        field_error(
            FIELD,
            "Informe o valor em reais, com vírgula nos centavos, sem sinal de menos. Deixe em branco se não souber.",
        )
    })
}

/// The issue date is only known when the invoice is issued, so the date rule waits until then (`typed_refusal`).
async fn ensure_acceptable_tx(tx: &mut Transaction<'_>, fee: &TaxedFee<'_>, typed_cents: i64) -> laravel::Result<()> {
    let (firm, payer) = load_parties(tx, fee).await?;
    let field = typed_field(&firm, payer.as_ref(), fee);
    if field.is_none() {
        return Err(field_error(FIELD, NOT_FOR_THIS_INVOICE));
    }
    // An answer that is still missing is asked for when the invoice is issued. Until then the fee is the only limit.
    let calculated = withholding_for(tx, fee).await?.unwrap_or(Withholding::NONE);
    with_typed_amount(calculated, field, typed_cents, fee.gross_cents)
        .map(|_| ())
        .map_err(|above| field_error(FIELD, &above))
}

async fn store_tx(
    tx: &mut Transaction<'_>,
    (firm_id, invoice_id, actor_id): (i64, i64, i64),
    previous: Option<i64>,
    typed_cents: Option<i64>,
) -> laravel::Result<()> {
    tx.query("UPDATE invoices SET typed_withheld_cents=$1 WHERE firm_id=$2 AND id=$3 AND status='rascunho'")
        .bind(typed_cents)
        .bind(firm_id)
        .bind(invoice_id)
        .update()
        .await?;
    let metadata = json!({"kind":"invoice","previous_cents":previous,"typed_cents":typed_cents});
    audit_tx(
        tx,
        firm_id,
        actor_id,
        "finance.invoice.withholding_typed",
        invoice_id,
        metadata,
    )
    .await
}
