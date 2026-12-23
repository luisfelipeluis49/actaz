//! Firm e-CNPJ A1 custody vault under ADR 0079/0086 rules, strictly separate from lawyer `filing_credentials` (#439).

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::{Firm, FirmPolicy, User, record_activity};
use crate::services::certificates::{
    CertificateError, LoadedA1Certificate, MAX_PFX_BYTES, SecretBytes, decrypt_field, unwrap_dek_for_domain,
};
use crate::services::retention::with_erasure;

pub use super::custody_store::append_usage_log;
use super::custody_store::{
    append_usage_log_tx, ensure_custody_enabled_and_cnpj_match_tx, find_summary, insert_firm_cert_tx,
};

pub const FIRM_CERT_KEK_DOMAIN: &[u8] = b"actaz.firm-cert.kek.v1\0";
pub const PURPOSE_WRAPPED_DEK: &str = "wrapped_dek";
pub const PURPOSE_A1_PFX: &str = "a1_pfx";
pub const PURPOSE_A1_PIN: &str = "a1_pin";
pub const MAX_FIRM_PFX_BYTES: usize = MAX_PFX_BYTES;
pub const MAX_FIRM_PIN_CHARS: usize = 128;

pub const ACTION_ENROLLED: &str = "enrolled";
pub const ACTION_NFSE_ISSUE: &str = "nfse_issue";
pub const ACTION_NFSE_QUERY: &str = "nfse_query";
pub const ACTION_NFSE_CANCEL: &str = "nfse_cancel";
pub const ACTION_REVOKED_PURGED: &str = "revoked_purged";

/// Safe, non-secret metadata shown in settings and NFS-e preview.
#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct FirmCertificateSummary {
    pub id: i64,
    pub label: String,
    pub subject_cn: String,
    pub cnpj: String,
    pub issuer_cn: Option<String>,
    pub serial_number: String,
    pub not_before: String,
    pub expires_at: String,
    pub status: String,
}

#[derive(db::FromRow)]
struct StoredFirmCertSecrets {
    id: i64,
    firm_id: i64,
    cnpj: String,
    expires_at: Timestamp,
    wrapped_dek: Option<String>,
    pfx_ciphertext: Option<Vec<u8>>,
    pin_ciphertext: Option<Vec<u8>>,
}

pub fn firm_cert_aad(firm_id: i64, cert_id: i64, purpose: &str) -> Vec<u8> {
    format!("actaz:firm-cert:v1:{firm_id}:{cert_id}:{purpose}").into_bytes()
}

async fn require_admin(actor: &User, firm: &Firm, message: &'static str) -> laravel::Result<()> {
    if !FirmPolicy::manage_site_identity(actor, firm).await {
        return Err(laravel::abort_with(403, message));
    }
    Ok(())
}

/// Gate 1: Administrator-only firm opt-in for e-CNPJ A1 custody.
pub async fn set_firm_cert_custody(
    firm: &Firm,
    actor: &User,
    enabled: bool,
    acknowledged: bool,
) -> laravel::Result<()> {
    require_admin(
        actor,
        firm,
        "Apenas administradores do escritório podem alterar a custódia do certificado e-CNPJ A1.",
    )
    .await?;
    if enabled && !acknowledged {
        return Err(invalid(
            "acknowledged",
            "Confirme a ciência dos termos de custódia do certificado e-CNPJ A1 antes de habilitar.",
        ));
    }
    update_firm_custody_flag(firm.id, actor.id, enabled).await?;
    let action = if enabled {
        "finance.nfse.cert_custody_enabled"
    } else {
        "finance.nfse.cert_custody_disabled"
    };
    record_activity(
        Some(firm.id),
        Some(actor.id),
        action,
        Some("Firm"),
        Some(firm.id),
        json!({ "enabled": enabled }),
    )
    .await?;
    Ok(())
}

async fn update_firm_custody_flag(firm_id: i64, actor_id: i64, enabled: bool) -> laravel::Result<()> {
    let opted_in_at = enabled.then(|| laravel::now().timestamp());
    let opted_in_by = enabled.then_some(actor_id);
    db::query!(
        "UPDATE firms
         SET nfse_cert_custody_enabled = {enabled},
             nfse_cert_opted_in_at = {opted_in_at},
             nfse_cert_opted_in_by = {opted_in_by},
             updated_at = NOW()
         WHERE id = {firm_id}"
    )
    .update()
    .await?;
    Ok(())
}

pub struct EnrollFirmCertInput {
    pub label: String,
    pub pfx_bytes: SecretBytes,
    pub pin: SecretBytes,
    pub consent_accepted: bool,
    pub consent_version: String,
}

/// Gate 2: Administrator uploads the firm's own ICP-Brasil e-CNPJ A1 `.pfx` + password.
pub async fn enroll_firm_ecnpj(
    firm: &Firm,
    actor: &User,
    input: EnrollFirmCertInput,
) -> laravel::Result<FirmCertificateSummary> {
    require_admin(
        actor,
        firm,
        "Apenas administradores do escritório podem cadastrar o certificado e-CNPJ A1.",
    )
    .await?;
    let (loaded, cnpj) = open_and_verify_ecnpj(&input).await?;
    let cert_id = db::transaction(async |tx| {
        ensure_custody_enabled_and_cnpj_match_tx(tx, firm.id, &cnpj).await?;
        let id = insert_firm_cert_tx(tx, firm.id, actor.id, &input, &loaded, &cnpj).await?;
        append_usage_log_tx(tx, firm.id, Some(id), Some(actor.id), None, ACTION_ENROLLED, "ok").await?;
        Ok(id)
    })
    .await?;
    record_activity(
        Some(firm.id),
        Some(actor.id),
        "finance.nfse.cert_enrolled",
        Some("firm_certificate"),
        Some(cert_id),
        json!({ "firm_certificate_id": cert_id }),
    )
    .await?;
    find_summary(firm.id, cert_id).await?.ok_or_else(|| laravel::abort(500))
}

async fn open_and_verify_ecnpj(input: &EnrollFirmCertInput) -> laravel::Result<(LoadedA1Certificate, String)> {
    validate_enroll_input(input)?;
    let loaded = LoadedA1Certificate::open_async(
        SecretBytes::from_slice(input.pfx_bytes.as_slice()),
        SecretBytes::from_slice(input.pin.as_slice()),
        laravel::now().timestamp(),
    )
    .await
    .map_err(map_cert_open_error)?;
    let cnpj = loaded
        .info()
        .cnpj()
        .ok_or_else(|| {
            invalid(
                "pfx",
                "Envie o certificado e-CNPJ A1 do escritório (certificados e-CPF pessoais devem ser cadastrados em Credenciais de Peticionamento).",
            )
        })?
        .to_owned();
    Ok((loaded, cnpj))
}

/// Revokes a firm e-CNPJ A1 certificate and immediately purges its wrapped DEK, PFX, and PIN.
pub async fn revoke_firm_certificate(firm: &Firm, cert_id: i64, actor: &User) -> laravel::Result<()> {
    require_admin(
        actor,
        firm,
        "Apenas administradores do escritório podem revogar o certificado e-CNPJ A1.",
    )
    .await?;
    let existing = db::query!("SELECT status FROM firm_certificates WHERE firm_id = {firm.id} AND id = {cert_id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if existing == "revoked" {
        return Err(laravel::abort_with(409, "Este certificado já foi revogado."));
    }
    purge_firm_cert_secrets(firm.id, cert_id, actor.id).await?;
    record_activity(
        Some(firm.id),
        Some(actor.id),
        "finance.nfse.cert_revoked",
        Some("firm_certificate"),
        Some(cert_id),
        json!({ "firm_certificate_id": cert_id }),
    )
    .await?;
    Ok(())
}

async fn purge_firm_cert_secrets(firm_id: i64, cert_id: i64, actor_id: i64) -> laravel::Result<()> {
    with_erasure(async || {
        let updated = db::query!(
            "UPDATE firm_certificates
             SET wrapped_dek = NULL, pfx_ciphertext = NULL, pin_ciphertext = NULL,
                 status = 'revoked', revoked_at = COALESCE(revoked_at, NOW()),
                 revoked_by_user_id = {actor_id}, updated_at = NOW()
             WHERE firm_id = {firm_id} AND id = {cert_id} AND status <> 'revoked'"
        )
        .update()
        .await?;
        if updated == 0 {
            return Err(laravel::abort_with(409, "Este certificado já foi revogado."));
        }
        append_usage_log(
            firm_id,
            Some(cert_id),
            Some(actor_id),
            None,
            ACTION_REVOKED_PURGED,
            "ok",
        )
        .await
    })
    .await
}

pub async fn list_firm_certificates(firm_id: i64) -> laravel::Result<Vec<FirmCertificateSummary>> {
    db::query!(
        "SELECT id, label, subject_cn, cnpj, issuer_cn, serial_number,
                not_before::text AS not_before, expires_at::text AS expires_at, status
         FROM firm_certificates
         WHERE firm_id = {firm_id}
         ORDER BY created_at DESC, id DESC"
    )
    .select_as::<FirmCertificateSummary>()
    .await
}

pub async fn active_certificate_summary(firm_id: i64) -> laravel::Result<Option<FirmCertificateSummary>> {
    let now = laravel::now().timestamp();
    db::query!(
        "SELECT fc.id, fc.label, fc.subject_cn, fc.cnpj, fc.issuer_cn, fc.serial_number,
                fc.not_before::text AS not_before, fc.expires_at::text AS expires_at, fc.status
         FROM firm_certificates fc
         JOIN firms f ON f.id = fc.firm_id
         WHERE fc.firm_id = {firm_id} AND f.nfse_cert_custody_enabled = TRUE
           AND fc.status = 'active' AND fc.expires_at > {now}
         ORDER BY fc.created_at DESC, fc.id DESC LIMIT 1"
    )
    .select_one_as::<FirmCertificateSummary>()
    .await
}

/// Ephemerally decrypts and unlocks the firm's active e-CNPJ A1 certificate into memory.
/// Enforces `firms.nfse_cert_custody_enabled = TRUE` (M3).
pub async fn load_active_firm_certificate(firm_id: i64) -> laravel::Result<(i64, String, LoadedA1Certificate)> {
    load_firm_certificate_filtered(firm_id, None).await
}

/// Loads the firm's active e-CNPJ A1 certificate strictly matching `expected_cnpj` (M2 + M3).
pub async fn load_firm_certificate_for_cnpj(
    firm_id: i64,
    expected_cnpj: &str,
) -> laravel::Result<(i64, String, LoadedA1Certificate)> {
    load_firm_certificate_filtered(firm_id, Some(expected_cnpj)).await
}

async fn load_firm_certificate_filtered(
    firm_id: i64,
    expected_cnpj: Option<&str>,
) -> laravel::Result<(i64, String, LoadedA1Certificate)> {
    let now = laravel::now().timestamp();
    let custody_on = db::query!("SELECT nfse_cert_custody_enabled FROM firms WHERE id = {firm_id}")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !custody_on {
        return Err(invalid(
            "certificate",
            "A custódia do certificado e-CNPJ A1 está desativada para este escritório. Reative-a nas configurações antes de continuar.",
        ));
    }
    let row = query_stored_cert(firm_id, expected_cnpj, now).await?;
    decrypt_and_open_stored_cert(row, now).await
}

async fn query_stored_cert(
    firm_id: i64,
    expected_cnpj: Option<&str>,
    now: Timestamp,
) -> laravel::Result<StoredFirmCertSecrets> {
    let row = if let Some(cnpj) = expected_cnpj {
        db::query!(
            "SELECT id, firm_id, cnpj, expires_at, wrapped_dek, pfx_ciphertext, pin_ciphertext
             FROM firm_certificates
             WHERE firm_id = {firm_id} AND cnpj = {cnpj} AND status = 'active' AND expires_at > {now}
             ORDER BY created_at DESC, id DESC LIMIT 1"
        )
        .select_one_as::<StoredFirmCertSecrets>()
        .await?
    } else {
        db::query!(
            "SELECT id, firm_id, cnpj, expires_at, wrapped_dek, pfx_ciphertext, pin_ciphertext
             FROM firm_certificates
             WHERE firm_id = {firm_id} AND status = 'active' AND expires_at > {now}
             ORDER BY created_at DESC, id DESC LIMIT 1"
        )
        .select_one_as::<StoredFirmCertSecrets>()
        .await?
    };
    row.ok_or_else(|| {
        let msg = if expected_cnpj.is_some() {
            "Nenhum certificado e-CNPJ A1 ativo correspondente ao CNPJ original desta NFS-e está disponível."
        } else {
            "Nenhum certificado e-CNPJ A1 ativo e válido está cadastrado para este escritório."
        };
        invalid("certificate", msg)
    })
}

async fn decrypt_and_open_stored_cert(
    row: StoredFirmCertSecrets,
    now: Timestamp,
) -> laravel::Result<(i64, String, LoadedA1Certificate)> {
    if row.expires_at <= now {
        return Err(invalid("certificate", "O certificado e-CNPJ A1 do escritório expirou."));
    }
    let (Some(wrapped), Some(pfx_ct), Some(pin_ct)) = (
        row.wrapped_dek.as_deref(),
        row.pfx_ciphertext.as_deref(),
        row.pin_ciphertext.as_deref(),
    ) else {
        return Err(laravel::abort(500));
    };
    let (dek, _) = unwrap_dek_for_domain(
        FIRM_CERT_KEK_DOMAIN,
        &firm_cert_aad(row.firm_id, row.id, PURPOSE_WRAPPED_DEK),
        wrapped,
    )?;
    let pfx = decrypt_field(&dek, &firm_cert_aad(row.firm_id, row.id, PURPOSE_A1_PFX), pfx_ct)?;
    let pin = decrypt_field(&dek, &firm_cert_aad(row.firm_id, row.id, PURPOSE_A1_PIN), pin_ct)?;
    let loaded = LoadedA1Certificate::open_async(pfx, pin, now)
        .await
        .map_err(map_cert_open_error)?;
    Ok((row.id, row.cnpj, loaded))
}

fn validate_enroll_input(input: &EnrollFirmCertInput) -> laravel::Result<()> {
    if !input.consent_accepted {
        return Err(invalid(
            "consent_accepted",
            "Aceite o termo de custódia antes de enviar o certificado e-CNPJ A1.",
        ));
    }
    let label = input.label.trim();
    if label.is_empty() || label.chars().count() > 160 {
        return Err(invalid("label", "Informe um rótulo válido (até 160 caracteres)."));
    }
    if input.pfx_bytes.is_empty() || input.pfx_bytes.len() > MAX_FIRM_PFX_BYTES {
        return Err(invalid("pfx", "Envie um arquivo .pfx/.p12 válido (até 64 KB)."));
    }
    let pin = input
        .pin
        .as_str()
        .map_err(|_| invalid("pin", "Senha do certificado inválida."))?;
    let pin_len = pin.chars().count();
    if pin_len == 0 || pin_len > MAX_FIRM_PIN_CHARS {
        return Err(invalid("pin", "Informe a senha do certificado (1 a 128 caracteres)."));
    }
    Ok(())
}

fn map_cert_open_error(err: CertificateError) -> laravel::Error {
    match err {
        CertificateError::WrongPassword => invalid("pin", "Senha do certificado .pfx/.p12 incorreta."),
        CertificateError::Busy => invalid(
            "pfx",
            "O servidor está ocupado validando outros certificados no momento. Tente novamente em alguns segundos.",
        ),
        CertificateError::PfxTooLarge { .. } => invalid("pfx", "Arquivo .pfx/.p12 excede o limite de 64 KB."),
        CertificateError::UnsupportedPfxAlgorithm => {
            invalid("pfx", "Algoritmo de criptografia do arquivo .pfx/.p12 não suportado.")
        }
        CertificateError::ExcessiveKdfWork => invalid(
            "pfx",
            "Arquivo .pfx/.p12 rejeitado por excesso de iterações de derivação.",
        ),
        CertificateError::KeyCertMismatch => invalid(
            "pfx",
            "A chave privada do arquivo .pfx/.p12 não corresponde ao certificado.",
        ),
        CertificateError::Expired { .. } => invalid("pfx", "Este certificado e-CNPJ A1 já está expirado."),
        CertificateError::NotYetValid { .. } => {
            invalid("pfx", "Este certificado e-CNPJ A1 ainda não entrou em vigência.")
        }
        CertificateError::NotIcpBrasil(_) => invalid(
            "pfx",
            "O certificado enviado não tem o formato esperado (X.509 v3, assinatura digital e CNPJ).",
        ),
        other => invalid(
            "pfx",
            other
                .refusal_message()
                .unwrap_or("Arquivo .pfx/.p12 inválido ou incompatível."),
        ),
    }
}
