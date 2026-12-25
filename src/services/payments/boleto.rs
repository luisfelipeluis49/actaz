use laravel::db;
use serde_json::json;

use super::{audit, validation_error};
use crate::services::client_documents::{self, ClientDocument, Writer};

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

/// The document of a payer, as the forms of the finance pages send it: the kind and the number.
pub async fn save_payer_document(
    firm_id: i64,
    contact_id: i64,
    kind: &str,
    document: &str,
    updated_by: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    let writer = Writer {
        member_id: Some(updated_by),
        user_id: Some(audit_user_id),
    };
    client_documents::save(firm_id, contact_id, &ClientDocument::of_kind(kind, document)?, writer).await
}
