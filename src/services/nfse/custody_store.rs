//! Database persistence helpers for firm e-CNPJ A1 custody and usage logs (#439, ADR 0086).

use laravel::db::{self, Transaction};

use crate::models::deadline_workflow::invalid;
use crate::services::certificates::{LoadedA1Certificate, encrypt_field, generate_dek, wrap_dek_for_domain};

use super::custody::{
    EnrollFirmCertInput, FIRM_CERT_KEK_DOMAIN, FirmCertificateSummary, PURPOSE_A1_PFX, PURPOSE_A1_PIN,
    PURPOSE_WRAPPED_DEK, firm_cert_aad,
};

pub async fn append_usage_log(
    firm_id: i64,
    cert_id: Option<i64>,
    user_id: Option<i64>,
    nfse_doc_id: Option<i64>,
    action: &str,
    outcome: &str,
) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO firm_certificate_usage_logs
            (firm_id, firm_certificate_id, user_id, nfse_document_id, action, outcome, created_at)
         VALUES ({firm_id}, {cert_id}, {user_id}, {nfse_doc_id}, {action}, {outcome}, NOW())"
    )
    .insert()
    .await?;
    Ok(())
}

pub(super) async fn append_usage_log_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    cert_id: Option<i64>,
    user_id: Option<i64>,
    nfse_doc_id: Option<i64>,
    action: &str,
    outcome: &str,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO firm_certificate_usage_logs
            (firm_id, firm_certificate_id, user_id, nfse_document_id, action, outcome, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, NOW())",
    )
    .bind(firm_id)
    .bind(cert_id)
    .bind(user_id)
    .bind(nfse_doc_id)
    .bind(action)
    .bind(outcome)
    .insert()
    .await?;
    Ok(())
}

pub(super) async fn ensure_custody_enabled_and_cnpj_match_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    cert_cnpj: &str,
) -> laravel::Result<()> {
    let enabled = tx
        .query("SELECT nfse_cert_custody_enabled FROM firms WHERE id = $1 FOR SHARE")
        .bind(firm_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !enabled {
        return Err(invalid(
            "cert_custody",
            "Habilite primeiro a custódia de certificado e-CNPJ A1 para o escritório.",
        ));
    }
    let configured_cnpj = tx
        .query("SELECT cnpj FROM firm_nfse_settings WHERE firm_id = $1")
        .bind(firm_id)
        .scalar::<Option<String>>()
        .await?
        .flatten();
    if let Some(expected) = configured_cnpj.filter(|v| !v.is_empty())
        && expected != cert_cnpj
    {
        return Err(invalid(
            "pfx",
            "O CNPJ do certificado e-CNPJ A1 diverge do CNPJ configurado nas definições de NFS-e do escritório.",
        ));
    }
    Ok(())
}

struct EncryptedCertEnvelope {
    wrapped_dek: String,
    pfx_ct: Vec<u8>,
    pin_ct: Vec<u8>,
}

fn encrypt_cert_envelope(
    firm_id: i64,
    cert_id: i64,
    input: &EnrollFirmCertInput,
) -> laravel::Result<EncryptedCertEnvelope> {
    let dek = generate_dek()?;
    let wrapped_dek = wrap_dek_for_domain(
        FIRM_CERT_KEK_DOMAIN,
        &firm_cert_aad(firm_id, cert_id, PURPOSE_WRAPPED_DEK),
        &dek,
    )?;
    let pfx_ct = encrypt_field(
        &dek,
        &firm_cert_aad(firm_id, cert_id, PURPOSE_A1_PFX),
        input.pfx_bytes.as_slice(),
    )?;
    let pin_ct = encrypt_field(
        &dek,
        &firm_cert_aad(firm_id, cert_id, PURPOSE_A1_PIN),
        input.pin.as_slice(),
    )?;
    Ok(EncryptedCertEnvelope {
        wrapped_dek,
        pfx_ct,
        pin_ct,
    })
}

pub(super) async fn insert_firm_cert_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    input: &EnrollFirmCertInput,
    loaded: &LoadedA1Certificate,
    cnpj: &str,
) -> laravel::Result<i64> {
    let cert_id = next_firm_cert_id_tx(tx).await?;
    let env = encrypt_cert_envelope(firm_id, cert_id, input)?;
    let info = loaded.info();
    tx.query(
        "INSERT INTO firm_certificates (
            id, firm_id, label, subject_cn, cnpj, issuer_cn, serial_number, fingerprint_sha256,
            not_before, expires_at, status, uploaded_by_user_id, consented_at, consent_version,
            wrapped_dek, pfx_ciphertext, pin_ciphertext, created_at, updated_at
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'active',$11,NOW(),$12,$13,$14,$15,NOW(),NOW())",
    )
    .bind(cert_id)
    .bind(firm_id)
    .bind(input.label.trim())
    .bind(&info.holder_cn)
    .bind(cnpj)
    .bind(info.issuer_cn.as_deref())
    .bind(&info.serial_number)
    .bind(&info.leaf_fingerprint_sha256)
    .bind(info.not_before)
    .bind(info.not_after)
    .bind(actor_id)
    .bind(input.consent_version.trim())
    .bind(env.wrapped_dek)
    .bind(env.pfx_ct)
    .bind(env.pin_ct)
    .insert()
    .await?;
    Ok(cert_id)
}

async fn next_firm_cert_id_tx(tx: &mut Transaction<'_>) -> laravel::Result<i64> {
    tx.query("SELECT nextval('firm_certificates_id_seq')")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

pub(super) async fn find_summary(firm_id: i64, cert_id: i64) -> laravel::Result<Option<FirmCertificateSummary>> {
    db::query!(
        "SELECT id, label, subject_cn, cnpj, issuer_cn, serial_number,
                not_before::text AS not_before, expires_at::text AS expires_at, status
         FROM firm_certificates WHERE firm_id = {firm_id} AND id = {cert_id}"
    )
    .select_one_as::<FirmCertificateSummary>()
    .await
}
