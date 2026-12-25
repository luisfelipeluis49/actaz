//! Certificate Custody Vault store operations: two-gate opt-in, enrollment, and revocation (#359, ADR 0079).

use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::filing_credential::{
    ACTION_ENROLLED, ACTION_REVOKED_PURGED, CLOUD_A3_PROVIDERS, KIND_A1_PFX, KIND_CLOUD_A3, OUTCOME_OK,
    PROVIDER_A1_VAULT, STATUS_ACTIVE, STATUS_REVOKED,
};
use crate::models::{FilingCredential, FilingCredentialPolicy, Firm, User, record_activity};
use crate::services::court_filing::credentials::a1_inspect::{InspectedA1Certificate, inspect_own_a1};
use crate::services::court_filing::credentials::crypto::{
    PURPOSE_A1_PFX, PURPOSE_A1_PIN, SecretBytes, aad, encrypt_field, generate_dek, wrap_dek,
};
use crate::services::court_filing::credentials::member_cpf::require_recorded_cpf_tx;
use crate::services::court_filing::credentials::usage::{append_usage_log, append_usage_log_tx};
use crate::services::retention::with_erasure;

/// Single `.pfx`/`.p12` size limit shared across enrollment and send (`services::certificates`, 64 KB).
pub use crate::services::certificates::MAX_PFX_BYTES;
pub const MAX_PIN_CHARS: usize = 128;

pub struct EnrollCloudA3Input {
    pub provider: String,
    pub label: String,
    pub subject_cn: String,
    pub oab_masked: Option<String>,
    pub issuer_cn: Option<String>,
    pub serial_number: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub credential_ref: SecretBytes,
    pub consent_accepted: bool,
    pub consent_version: String,
}

pub struct EnrollA1Input {
    pub label: String,
    pub oab_masked: Option<String>,
    pub pfx_bytes: SecretBytes,
    pub pin: SecretBytes,
    pub consent_accepted: bool,
    pub consent_version: String,
    /// Leaf SHA-256 fingerprint shown to the lawyer during inspection; when present, enrollment
    /// refuses if the uploaded file differs from the inspected certificate (#457).
    pub confirmed_fingerprint: Option<String>,
}

/// Gate 1 (firm-level): toggles opt-in A1 certificate custody for `firm`. Administrator only.
pub async fn set_firm_a1_custody(
    firm: &Firm,
    actor: &User,
    enabled: bool,
    acknowledged: bool,
) -> laravel::Result<Firm> {
    if !FilingCredentialPolicy::manage_a1_opt_in(actor, firm).await {
        return Err(laravel::abort_with(
            403,
            "Apenas administradores do escritório podem alterar a custódia de certificado A1.",
        ));
    }
    if enabled && !acknowledged {
        return Err(invalid(
            "acknowledged",
            "Confirme a ciência dos termos de custódia de certificado A1 antes de habilitar.",
        ));
    }
    persist_firm_a1_opt_in(firm.id, actor.id, enabled).await?;
    Firm::find_or_fail(firm.id).await
}

async fn persist_firm_a1_opt_in(firm_id: i64, actor_id: i64, enabled: bool) -> laravel::Result<()> {
    let opted_in_at = enabled.then(|| laravel::now().timestamp());
    let opted_in_by = enabled.then_some(actor_id);
    db::query!(
        "UPDATE firms
         SET court_filing_a1_custody_enabled = {enabled},
             court_filing_a1_opted_in_at = {opted_in_at},
             court_filing_a1_opted_in_by = {opted_in_by},
             updated_at = NOW()
         WHERE id = {firm_id}"
    )
    .update()
    .await?;
    let action = if enabled {
        "court_filing.a1_custody_enabled"
    } else {
        "court_filing.a1_custody_disabled"
    };
    record_activity(
        Some(firm_id),
        Some(actor_id),
        action,
        Some("firm"),
        Some(firm_id),
        json!({ "enabled": enabled }),
    )
    .await?;
    Ok(())
}

/// Enrolls the authenticated lawyer's own Cloud A3 PSC credential reference (preferred; no firm A1 opt-in required).
pub async fn enroll_cloud_a3(
    firm_id: i64,
    actor: &User,
    input: EnrollCloudA3Input,
) -> laravel::Result<FilingCredential> {
    validate_cloud_a3_input(&input)?;
    let ref_str = input
        .credential_ref
        .as_str()
        .map_err(|_| invalid("credential_ref", "Referência de credencial inválida."))?
        .trim();
    let encrypted_ref = crypt::encrypt_string(ref_str)?;

    let cred_id = db::transaction(async |tx| {
        let id = insert_cloud_a3_tx(tx, firm_id, actor.id, &input, &encrypted_ref).await?;
        log_enrolled_tx(tx, firm_id, id, actor.id).await?;
        Ok(id)
    })
    .await?;

    record_activity(
        Some(firm_id),
        Some(actor.id),
        "court_filing.credential_enrolled",
        Some("filing_credential"),
        Some(cred_id),
        json!({ "credential_id": cred_id, "kind": KIND_CLOUD_A3, "provider": input.provider.trim() }),
    )
    .await?;
    FilingCredential::find_or_fail(cred_id).await
}

/// Gate 2 (individual lawyer): opens `actor`'s own A1 e-CPF `.pfx` + PIN via `services::certificates`,
/// reads holder/issuer/serial/expiry strictly from the certificate, and enrolls under per-credential
/// envelope encryption (#359, #457).
pub async fn enroll_a1_certificate(
    firm: &Firm,
    actor: &User,
    input: EnrollA1Input,
) -> laravel::Result<FilingCredential> {
    if !firm.court_filing_a1_custody_enabled {
        return Err(invalid(
            "a1_custody",
            "Custódia de certificado A1 não habilitada pelo administrador do escritório.",
        ));
    }
    validate_a1_consent_and_label(&input)?;
    let (inspected, holder_cpf) = inspect_own_a1(firm.id, actor.id, &input.pfx_bytes, &input.pin).await?;
    verify_confirmed_fingerprint(input.confirmed_fingerprint.as_deref(), &inspected)?;

    let cred_id = db::transaction(async |tx| {
        ensure_a1_custody_enabled_tx(tx, firm.id).await?;
        require_recorded_cpf_tx(tx, firm.id, actor.id, &holder_cpf).await?;
        let id = insert_a1_tx(tx, firm.id, actor.id, &input, &inspected).await?;
        log_enrolled_tx(tx, firm.id, id, actor.id).await?;
        Ok(id)
    })
    .await?;

    record_activity(
        Some(firm.id),
        Some(actor.id),
        "court_filing.credential_enrolled",
        Some("filing_credential"),
        Some(cred_id),
        json!({ "credential_id": cred_id, "kind": KIND_A1_PFX, "provider": PROVIDER_A1_VAULT }),
    )
    .await?;
    FilingCredential::find_or_fail(cred_id).await
}

/// Revokes a credential and immediately purges its wrapped DEK, `.pfx`, PIN, and cloud ref.
pub async fn revoke_and_purge(firm_id: i64, credential_id: i64, actor: &User) -> laravel::Result<FilingCredential> {
    let credential = FilingCredential::query()
        .filter(FilingCredential::firm_id.eq(firm_id) & FilingCredential::id.eq(credential_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !FilingCredentialPolicy::revoke(actor, &credential).await {
        return Err(laravel::abort_with(
            403,
            "Você não tem permissão para revogar esta credencial.",
        ));
    }
    if credential.status == STATUS_REVOKED {
        return Err(laravel::abort_with(409, "Esta credencial já foi revogada."));
    }
    purge_credential_secrets(firm_id, credential_id, actor.id).await?;
    record_activity(
        Some(firm_id),
        Some(actor.id),
        "court_filing.credential_revoked",
        Some("filing_credential"),
        Some(credential_id),
        json!({ "credential_id": credential_id }),
    )
    .await?;
    FilingCredential::find_or_fail(credential_id).await
}

async fn purge_credential_secrets(firm_id: i64, credential_id: i64, actor_id: i64) -> laravel::Result<()> {
    with_erasure(async || {
        let updated = db::query!(
            "UPDATE filing_credentials
             SET wrapped_dek = NULL, pfx_ciphertext = NULL, pin_ciphertext = NULL,
                 cloud_credential_ref_encrypted = NULL, status = {STATUS_REVOKED},
                 revoked_at = COALESCE(revoked_at, NOW()), revoked_by_user_id = {actor_id}, updated_at = NOW()
             WHERE firm_id = {firm_id} AND id = {credential_id} AND status <> {STATUS_REVOKED}"
        )
        .update()
        .await?;
        if updated == 0 {
            return Err(laravel::abort_with(409, "Esta credencial já foi revogada."));
        }
        append_usage_log(
            firm_id,
            Some(credential_id),
            Some(actor_id),
            None,
            ACTION_REVOKED_PURGED,
            OUTCOME_OK,
            None,
        )
        .await
    })
    .await
}

async fn ensure_a1_custody_enabled_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    let enabled = tx
        .query("SELECT court_filing_a1_custody_enabled FROM firms WHERE id = $1 FOR SHARE")
        .bind(firm_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !enabled {
        return Err(invalid(
            "a1_custody",
            "Custódia de certificado A1 não habilitada pelo administrador do escritório.",
        ));
    }
    Ok(())
}

async fn insert_cloud_a3_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    input: &EnrollCloudA3Input,
    encrypted_ref: &str,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO filing_credentials (
            firm_id, user_id, kind, provider, label, subject_cn, oab_masked, issuer_cn, serial_number,
            expires_at, status, consented_at, consent_version, cloud_credential_ref_encrypted, created_at, updated_at
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,NOW(),$12,$13,NOW(),NOW())
        RETURNING id",
    )
    .bind(firm_id)
    .bind(user_id)
    .bind(KIND_CLOUD_A3)
    .bind(input.provider.trim())
    .bind(input.label.trim())
    .bind(input.subject_cn.trim())
    .bind(clean_opt(input.oab_masked.as_deref()))
    .bind(clean_opt(input.issuer_cn.as_deref()))
    .bind(clean_opt(input.serial_number.as_deref()))
    .bind(input.expires_at)
    .bind(STATUS_ACTIVE)
    .bind(input.consent_version.trim())
    .bind(encrypted_ref)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

async fn insert_a1_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    input: &EnrollA1Input,
    inspected: &InspectedA1Certificate,
) -> laravel::Result<i64> {
    let cred_id = tx
        .query("SELECT nextval('filing_credentials_id_seq')")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    let (wrapped, pfx_ct, pin_ct) = encrypt_a1_envelope(firm_id, cred_id, user_id, input)?;
    let sql = "INSERT INTO filing_credentials (
        id, firm_id, user_id, kind, provider, label, subject_cn, oab_masked, issuer_cn, serial_number,
        expires_at, status, consented_at, consent_version, wrapped_dek, pfx_ciphertext, pin_ciphertext,
        created_at, updated_at
    ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,NOW(),$13,$14,$15,$16,NOW(),NOW())";
    tx.query(sql)
        .bind(cred_id)
        .bind(firm_id)
        .bind(user_id)
        .bind(KIND_A1_PFX)
        .bind(PROVIDER_A1_VAULT)
        .bind(input.label.trim())
        .bind(&inspected.holder_cn)
        .bind(clean_opt(input.oab_masked.as_deref()))
        .bind(clean_opt(inspected.issuer_cn.as_deref()))
        .bind(clean_opt(Some(&inspected.serial_number)))
        .bind(Some(inspected.not_after))
        .bind(STATUS_ACTIVE)
        .bind(input.consent_version.trim())
        .bind(wrapped)
        .bind(pfx_ct)
        .bind(pin_ct)
        .insert()
        .await?;
    Ok(cred_id)
}

fn encrypt_a1_envelope(
    firm_id: i64,
    cred_id: i64,
    user_id: i64,
    input: &EnrollA1Input,
) -> laravel::Result<(String, Vec<u8>, Vec<u8>)> {
    let dek = generate_dek()?;
    let wrapped = wrap_dek(firm_id, cred_id, user_id, &dek)?;
    let pfx_ct = encrypt_field(
        &dek,
        &aad(firm_id, cred_id, user_id, PURPOSE_A1_PFX),
        input.pfx_bytes.as_slice(),
    )?;
    let pin_ct = encrypt_field(
        &dek,
        &aad(firm_id, cred_id, user_id, PURPOSE_A1_PIN),
        input.pin.as_slice(),
    )?;
    Ok((wrapped, pfx_ct, pin_ct))
}

fn validate_common(
    label: &str,
    subject_cn: &str,
    consent_accepted: bool,
    consent_version: &str,
) -> laravel::Result<()> {
    if !consent_accepted {
        return Err(invalid(
            "consent_accepted",
            "É obrigatório aceitar o termo de consentimento para cadastrar a credencial.",
        ));
    }
    let version = consent_version.trim();
    if version.is_empty() || version.chars().count() > 32 {
        return Err(invalid("consent_version", "Versão do termo de consentimento inválida."));
    }
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 160 {
        return Err(invalid("label", "Informe um rótulo válido (até 160 caracteres)."));
    }
    let subject = subject_cn.trim();
    if subject.is_empty() || subject.chars().count() > 255 {
        return Err(invalid("subject_cn", "Informe o titular (CN) do certificado."));
    }
    Ok(())
}

fn validate_cloud_a3_input(input: &EnrollCloudA3Input) -> laravel::Result<()> {
    validate_common(
        &input.label,
        &input.subject_cn,
        input.consent_accepted,
        &input.consent_version,
    )?;
    if !CLOUD_A3_PROVIDERS.contains(&input.provider.trim()) {
        return Err(invalid("provider", "Provedor Cloud A3 inválido."));
    }
    let ref_str = input
        .credential_ref
        .as_str()
        .map_err(|_| invalid("credential_ref", "Referência de credencial inválida."))?
        .trim();
    if ref_str.is_empty() || ref_str.chars().count() > 512 {
        return Err(invalid(
            "credential_ref",
            "Informe a referência da credencial Cloud A3.",
        ));
    }
    Ok(())
}

fn validate_a1_consent_and_label(input: &EnrollA1Input) -> laravel::Result<()> {
    if !input.consent_accepted {
        return Err(invalid(
            "consent_accepted",
            "É obrigatório aceitar o termo de consentimento para cadastrar a credencial.",
        ));
    }
    let version = input.consent_version.trim();
    if version.is_empty() || version.chars().count() > 32 {
        return Err(invalid("consent_version", "Versão do termo de consentimento inválida."));
    }
    let label = input.label.trim();
    if label.is_empty() || label.chars().count() > 160 {
        return Err(invalid("label", "Informe um rótulo válido (até 160 caracteres)."));
    }
    Ok(())
}

fn verify_confirmed_fingerprint(expected: Option<&str>, inspected: &InspectedA1Certificate) -> laravel::Result<()> {
    let Some(fp) = expected.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    if !fp.eq_ignore_ascii_case(&inspected.fingerprint_sha256) {
        return Err(invalid(
            "pfx",
            "O arquivo enviado difere do certificado conferido. Leia novamente os dados do certificado antes de confirmar.",
        ));
    }
    Ok(())
}

async fn log_enrolled_tx(tx: &mut Transaction<'_>, firm_id: i64, cred_id: i64, user_id: i64) -> laravel::Result<()> {
    append_usage_log_tx(
        tx,
        firm_id,
        Some(cred_id),
        Some(user_id),
        None,
        ACTION_ENROLLED,
        OUTCOME_OK,
        None,
    )
    .await
}

fn clean_opt(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)
}
