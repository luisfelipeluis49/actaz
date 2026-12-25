use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use super::{audit, validation_error};

pub struct BoletoAttestations<'a> {
    pub provider_confirmed: bool,
    pub provider_on: &'a str,
    pub provider_reference: &'a str,
    pub settings_verified: bool,
    pub settings_on: &'a str,
    pub settings_reference: &'a str,
    pub dashboard_verified: bool,
    pub dashboard_on: &'a str,
    pub dashboard_reference: &'a str,
    pub serasa_verified: bool,
    pub serasa_on: &'a str,
    pub serasa_reference: &'a str,
}

pub async fn record_boleto_attestations(
    firm_id: i64,
    attestations: BoletoAttestations<'_>,
    user_id: i64,
) -> laravel::Result<()> {
    let references = [
        ("provider_reference", attestations.provider_reference),
        ("settings_reference", attestations.settings_reference),
        ("dashboard_reference", attestations.dashboard_reference),
        ("serasa_reference", attestations.serasa_reference),
    ];
    if !attestations.provider_confirmed
        || !attestations.settings_verified
        || !attestations.dashboard_verified
        || !attestations.serasa_verified
    {
        return validation_error(
            "attestations",
            "Confirme as quatro verificações antes de liberar boletos em produção.",
        );
    }
    for (field, reference) in references {
        if reference.trim().is_empty() || reference.chars().count() > 120 {
            return validation_error(
                field,
                "Informe uma referência de até 120 caracteres para cada verificação.",
            );
        }
    }
    db::transaction(async |tx| {
        tx.query("UPDATE firms SET boleto_liberado=TRUE,boleto_confirmed_on=$1::date,boleto_confirmation_reference=$2,boleto_settings_verified_on=$3::date,boleto_settings_reference=$4,boleto_dashboard_verified_on=$5::date,boleto_dashboard_reference=$6,boleto_serasa_verified_on=$7::date,boleto_serasa_reference=$8 WHERE id=$9")
            .bind(attestations.provider_on).bind(attestations.provider_reference.trim())
            .bind(attestations.settings_on).bind(attestations.settings_reference.trim())
            .bind(attestations.dashboard_on).bind(attestations.dashboard_reference.trim())
            .bind(attestations.serasa_on).bind(attestations.serasa_reference.trim()).bind(firm_id).update().await?;
        audit(tx, firm_id, user_id, "finance.payment_boleto.released", "Firm", firm_id, json!({"kind": "full_provider_safety_attestation"})).await
    }).await
}

pub async fn save_payer_document(
    firm_id: i64,
    contact_id: i64,
    kind: &str,
    document: &str,
    updated_by: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    let document = PayerDocument::parse(kind, document)?;
    db::transaction(async |tx| {
        save_payer_document_tx(tx, (firm_id, contact_id), &document, updated_by, audit_user_id).await
    })
    .await
}

/// A CPF or CNPJ that passed its check digits.
pub(crate) struct PayerDocument<'a> {
    kind: &'a str,
    digits: String,
}

impl<'a> PayerDocument<'a> {
    pub(crate) fn parse(kind: &'a str, document: &str) -> laravel::Result<Self> {
        let digits: String = document
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|character| character.to_ascii_uppercase())
            .collect();
        if !valid_brazilian_document(kind, &digits) {
            return validation_error("document", "Informe um CPF ou CNPJ válido.");
        }
        Ok(Self { kind, digits })
    }
}

pub(crate) async fn save_payer_document_tx(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    document: &PayerDocument<'_>,
    updated_by: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    let kind = document.kind;
    let encrypted = crypt::encrypt_string(&document.digits)?;
    tx.query("SELECT id FROM contacts WHERE firm_id=$1 AND id=$2 FOR NO KEY UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    forget_answers_of_another_document(tx, firm_id, contact_id, &document.digits).await?;
    // `updated_at` is also the revision that an open page answers for, so each save needs its own moment.
    tx.query("INSERT INTO finance_contact_documents(firm_id,contact_id,document_kind,document_encrypted,updated_by) VALUES($1,$2,$3,$4,$5) ON CONFLICT(firm_id,contact_id) DO UPDATE SET document_kind=EXCLUDED.document_kind,document_encrypted=EXCLUDED.document_encrypted,updated_by=EXCLUDED.updated_by,updated_at=clock_timestamp()")
        .bind(firm_id).bind(contact_id).bind(kind).bind(encrypted).bind(updated_by).insert().await?;
    crate::services::contact_match_keys::recompute_for_contact(tx, firm_id, contact_id).await?;
    audit(
        tx,
        firm_id,
        audit_user_id,
        "finance.payer_document.updated",
        "Contact",
        contact_id,
        json!({"kind": kind}),
    )
    .await
}

/// The tax answers and the address belong to the CPF or CNPJ they were given for. Another number starts without them,
/// so no note goes out with the answers of somebody else (#459).
async fn forget_answers_of_another_document(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    document: &str,
) -> laravel::Result<()> {
    let stored = tx
        .query("SELECT document_encrypted FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<crypt::Encrypted<String>>()
        .await?;
    if stored.is_none_or(|stored| stored.as_str() == document) {
        return Ok(());
    }
    tx.query(
        "UPDATE finance_contact_documents SET address_encrypted=NULL, personal_use=NULL, public_body_level=NULL,
            federal_state_company=NULL, csll_agreement=NULL
         WHERE firm_id=$1 AND contact_id=$2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}

fn valid_brazilian_document(kind: &str, digits: &str) -> bool {
    match kind {
        "cpf" => valid_cpf(digits),
        "cnpj" => crate::support::br_documents::valid_cnpj(digits),
        _ => false,
    }
}

fn valid_cpf(digits: &str) -> bool {
    if digits.len() != 11 || !digits.bytes().all(|digit| digit.is_ascii_digit()) {
        return false;
    }
    if digits.bytes().all(|digit| digit == digits.as_bytes()[0]) {
        return false;
    }
    let numbers = digits.bytes().map(|digit| i32::from(digit - b'0')).collect::<Vec<_>>();
    let first = (0..9).map(|index| numbers[index] * (10 - index as i32)).sum::<i32>() % 11;
    let first = if first < 2 { 0 } else { 11 - first };
    let second = (0..10).map(|index| numbers[index] * (11 - index as i32)).sum::<i32>() % 11;
    let second = if second < 2 { 0 } else { 11 - second };
    numbers[9] == first && numbers[10] == second
}
