use laravel::crypt;
use laravel::db;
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
    let normalized: String = document
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_uppercase())
        .collect();
    if !valid_brazilian_document(kind, &normalized) {
        return validation_error("document", "Informe um CPF ou CNPJ válido.");
    }
    let encrypted = crypt::encrypt_string(&normalized)?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM contacts WHERE firm_id=$1 AND id=$2 FOR NO KEY UPDATE").bind(firm_id).bind(contact_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        tx.query("INSERT INTO finance_contact_documents(firm_id,contact_id,document_kind,document_encrypted,updated_by) VALUES($1,$2,$3,$4,$5) ON CONFLICT(firm_id,contact_id) DO UPDATE SET document_kind=EXCLUDED.document_kind,document_encrypted=EXCLUDED.document_encrypted,updated_by=EXCLUDED.updated_by,updated_at=now()")
            .bind(firm_id).bind(contact_id).bind(kind).bind(encrypted).bind(updated_by).insert().await?;
        crate::services::contact_match_keys::recompute_for_contact(tx, firm_id, contact_id).await?;
        audit(tx, firm_id, audit_user_id, "finance.payer_document.updated", "Contact", contact_id, json!({"kind": kind})).await
    }).await
}

fn valid_brazilian_document(kind: &str, digits: &str) -> bool {
    match kind {
        "cpf" => valid_cpf(digits),
        "cnpj" => valid_cnpj(digits),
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

fn valid_cnpj(digits: &str) -> bool {
    if digits.len() != 14 {
        return false;
    }
    let bytes = digits.as_bytes();
    if !bytes[..12].iter().all(u8::is_ascii_alphanumeric) || !bytes[12..].iter().all(u8::is_ascii_digit) {
        return false;
    }
    if bytes.iter().all(|byte| byte == &bytes[0]) {
        return false;
    }
    let (Some(first), Some(second)) = (cnpj_check_digit(&bytes[..12]), cnpj_check_digit(&bytes[..13])) else {
        return false;
    };
    bytes[12] == b'0' + first && bytes[13] == b'0' + second
}

fn cnpj_check_digit(body: &[u8]) -> Option<u8> {
    let weights: &[i32] = match body.len() {
        12 => &[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2],
        13 => &[6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2],
        _ => return None,
    };
    let sum = body.iter().zip(weights).try_fold(0_i32, |sum, (byte, weight)| {
        let value = match byte {
            b'0'..=b'9' => i32::from(*byte - b'0'),
            b'A'..=b'Z' => i32::from(*byte - b'0'),
            _ => return None,
        };
        sum.checked_add(value * weight)
    })?;
    let remainder = sum % 11;
    Some(if remainder < 2 { 0 } else { (11 - remainder) as u8 })
}
