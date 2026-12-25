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
const NOTHING_LEFT: &str = "O valor retido digitado, somado às outras retenções, precisa ser menor que os honorários da fatura. Corrija o valor no rascunho.";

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

    fn from_code(code: &str) -> Option<Self> {
        [Self::Contributions, Self::PublicBody, Self::Receipt]
            .into_iter()
            .find(|field| field.code() == code)
    }

    const fn meaning(self) -> &'static str {
        match self {
            Self::Contributions => "PIS, COFINS e CSLL retidos por uma empresa",
            Self::PublicBody => "todos os tributos federais retidos por um órgão público",
            Self::Receipt => "IRPF e INSS retidos de um advogado autônomo",
        }
    }
}

/// The amount of an invoice, and what it stood for when a person typed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TypedAmount {
    pub(super) cents: i64,
    pub(super) field: TypedField,
}

impl TypedAmount {
    /// From `typed_withheld_cents` and `typed_withheld_kind`, which the database keeps both empty or both set.
    pub(super) fn from_stored(cents: Option<i64>, kind: Option<&str>) -> Option<Self> {
        let field = kind.and_then(TypedField::from_code)?;
        cents.map(|cents| Self { cents, field })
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

/// Why an invoice cannot keep its typed amount: nobody withholds now, the date is not right, or the client or the firm
/// changed and the amount would stand for other taxes. It is never dropped or reread in silence: a person typed it.
pub(super) fn typed_refusal(
    typed: TypedAmount,
    now: Option<TypedField>,
    fee: &TaxedFee<'_>,
    start: TaxStart,
) -> Option<String> {
    let Some(now) = now else {
        return Some(NOT_FOR_THIS_INVOICE.to_owned());
    };
    if now == TypedField::Contributions && start.covers(fee.issued_on) {
        return Some(calculated_from(start, fee.competence_month));
    }
    (now != typed.field).then(|| {
        format!(
            "O valor retido foi digitado como {}. O cliente ou o escritório mudou, e agora ele seria {}. Confira o valor no rascunho e salve de novo, ou apague, para emitir.",
            typed.field.meaning(),
            now.meaning()
        )
    })
}

/// An invoice for services from before the new rules can still have the date of an earlier day.
fn calculated_from(start: TaxStart, competence_month: &str) -> String {
    let day = start.br();
    let earlier = if start.covers(competence_month) {
        String::new()
    } else {
        format!(", ou informe uma data de emissão anterior a {day}")
    };
    format!(
        "O valor retido digitado só vale em faturas emitidas antes de {day}. A partir desse dia o ActaZ calcula a retenção deste cliente. Para emitir, apague o valor no rascunho{earlier}."
    )
}

/// Puts the typed amount beside what ActaZ calculated, or in its place. Withholding never takes the whole fee.
pub(super) fn with_typed_amount(
    calculated: Withholding,
    typed: TypedAmount,
    gross_cents: i64,
) -> Result<Withholding, String> {
    let keeps_irrf = typed.field == TypedField::Contributions;
    let tax = Withholding {
        irrf_cents: if keeps_irrf { calculated.irrf_cents } else { 0 },
        irrf_calculated: keeps_irrf,
        csll_cents: 0,
        contributions_calculated: false,
        typed_cents: Some(typed.cents),
        ..calculated
    };
    if typed.cents >= gross_cents || tax.total_cents() >= gross_cents {
        return Err(NOTHING_LEFT.to_owned());
    }
    Ok(tax)
}

/// Saves the amount typed on a draft. Empty means that nobody answered; zero is an answer. `shown_kind` is what the page
/// said that the amount stands for: a page that is out of date must not give it another meaning.
pub async fn set_typed_withholding(
    firm_id: i64,
    invoice_id: i64,
    typed_brl: Option<&str>,
    shown_kind: Option<&str>,
    actor_id: i64,
) -> laravel::Result<()> {
    let typed_cents = parse_typed_amount(typed_brl)?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let (client_contact_id, competence_month, public_body_payer, cents, kind) = tx
            .query(
                "SELECT client_contact_id,competence_month::text,public_body_payer,typed_withheld_cents,typed_withheld_kind
                 FROM invoices WHERE firm_id=$1 AND id=$2 AND status='rascunho' FOR UPDATE",
            )
            .bind(firm_id)
            .bind(invoice_id)
            .select_one_as::<(i64, String, bool, Option<i64>, Option<String>)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let fee = TaxedFee {
            firm_id,
            client_contact_id,
            gross_cents: draft_gross_tx(tx, firm_id, invoice_id).await?,
            competence_month: &competence_month,
            issued_on: &today,
            public_body_payer,
            typed: None,
        };
        let previous = TypedAmount::from_stored(cents, kind.as_deref());
        let typed = acceptable_tx(tx, &fee, typed_cents, shown_kind).await?;
        if typed != previous {
            store_tx(tx, (firm_id, invoice_id, actor_id), previous, typed).await?;
        }
        Ok(())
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
async fn acceptable_tx(
    tx: &mut Transaction<'_>,
    fee: &TaxedFee<'_>,
    cents: Option<i64>,
    shown_kind: Option<&str>,
) -> laravel::Result<Option<TypedAmount>> {
    let Some(cents) = cents else {
        return Ok(None);
    };
    let (firm, payer) = load_parties(tx, fee).await?;
    let field = typed_field(&firm, payer.as_ref(), fee).ok_or_else(|| field_error(FIELD, NOT_FOR_THIS_INVOICE))?;
    if shown_kind.is_some_and(|shown| shown != field.code()) {
        let now = field.meaning();
        return Err(field_error(
            FIELD,
            &format!(
                "O cliente ou o escritório mudou depois que esta página abriu. Agora o valor seria {now}. Confira e salve de novo."
            ),
        ));
    }
    let typed = TypedAmount { cents, field };
    // An answer that is still missing is asked for when the invoice is issued. Until then the fee is the only limit.
    let calculated = withholding_for(tx, fee).await?.unwrap_or(Withholding::NONE);
    with_typed_amount(calculated, typed, fee.gross_cents)
        .map(|_| Some(typed))
        .map_err(|refusal| field_error(FIELD, &refusal))
}

async fn store_tx(
    tx: &mut Transaction<'_>,
    (firm_id, invoice_id, actor_id): (i64, i64, i64),
    previous: Option<TypedAmount>,
    typed: Option<TypedAmount>,
) -> laravel::Result<()> {
    let cents = |amount: Option<TypedAmount>| amount.map(|typed| typed.cents);
    let code = |amount: Option<TypedAmount>| amount.map(|typed| typed.field.code());
    tx.query(
        "UPDATE invoices SET typed_withheld_cents=$1,typed_withheld_kind=$2 WHERE firm_id=$3 AND id=$4 AND status='rascunho'",
    )
    .bind(cents(typed))
    .bind(code(typed))
    .bind(firm_id)
    .bind(invoice_id)
    .update()
    .await?;
    let metadata = json!({"kind":"invoice","previous_cents":cents(previous),"previous_as":code(previous),
        "typed_cents":cents(typed),"typed_as":code(typed)});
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
