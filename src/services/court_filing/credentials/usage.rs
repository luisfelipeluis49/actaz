//! Active credential resolution, ephemeral A1 decryption, and append-only usage log helpers (#359).

use laravel::db::{self, Transaction};

use crate::models::FilingCredential;
use crate::models::deadline_workflow::invalid;
use crate::models::filing_credential::{KIND_CLOUD_A3, STATUS_ACTIVE};
use crate::services::court_filing::credentials::crypto::{
    PURPOSE_A1_PFX, PURPOSE_A1_PIN, SecretBytes, aad, decrypt_field, unwrap_dek,
};

/// Lists active, non-expired credentials owned by `user_id` in `firm_id` (Cloud A3 first).
pub async fn list_active_for_actor(firm_id: i64, user_id: i64) -> laravel::Result<Vec<FilingCredential>> {
    let now = laravel::now().timestamp();
    let mut rows = FilingCredential::query()
        .filter(
            FilingCredential::firm_id.eq(firm_id)
                & FilingCredential::user_id.eq(user_id)
                & FilingCredential::status.eq(STATUS_ACTIVE),
        )
        .order_by(FilingCredential::created_at.desc())
        .order_by(FilingCredential::id.desc())
        .get()
        .await?;
    rows.retain(|c| c.is_usable_at(now));
    rows.sort_by_key(|c| if c.kind == KIND_CLOUD_A3 { 0_u8 } else { 1_u8 });
    Ok(rows)
}

/// Resolves the credential to use for `actor_user_id`: explicit `requested_id` (must belong to actor)
/// or automatic preference (Cloud A3 preferred over opt-in A1).
pub async fn resolve_active_for_actor(
    firm_id: i64,
    actor_user_id: i64,
    requested_id: Option<i64>,
) -> laravel::Result<FilingCredential> {
    let now = laravel::now().timestamp();
    if let Some(id) = requested_id {
        let cred = FilingCredential::query()
            .filter(FilingCredential::firm_id.eq(firm_id) & FilingCredential::id.eq(id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if cred.user_id != actor_user_id {
            return Err(laravel::abort_with(
                403,
                "Somente o titular do certificado pode utilizá-lo para protocolar (Súmula 115 STJ).",
            ));
        }
        if !cred.is_usable_at(now) {
            return Err(invalid(
                "credential_id",
                "A credencial selecionada está revogada ou expirada.",
            ));
        }
        return Ok(cred);
    }
    list_active_for_actor(firm_id, actor_user_id)
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| {
            invalid(
                "credential_id",
                "Cadastre um certificado A3 em nuvem ou A1 opt-in ativo antes de protocolar via bot.",
            )
        })
}

/// Ephemerally decrypts A1 `.pfx` and PIN into zeroizing `SecretBytes`.
pub fn decrypt_a1_material(credential: &FilingCredential) -> laravel::Result<(SecretBytes, SecretBytes)> {
    let (Some(wrapped), Some(pfx_ct), Some(pin_ct)) = (
        credential.wrapped_dek.as_deref(),
        credential.pfx_ciphertext.as_deref(),
        credential.pin_ciphertext.as_deref(),
    ) else {
        return Err(laravel::abort(500));
    };
    let (dek, _) = unwrap_dek(credential.firm_id, credential.id, credential.user_id, wrapped)?;
    let pfx_aad = aad(credential.firm_id, credential.id, credential.user_id, PURPOSE_A1_PFX);
    let pin_aad = aad(credential.firm_id, credential.id, credential.user_id, PURPOSE_A1_PIN);
    let pfx = decrypt_field(&dek, &pfx_aad, pfx_ct)?;
    let pin = decrypt_field(&dek, &pin_aad, pin_ct)?;
    Ok((pfx, pin))
}

#[allow(clippy::too_many_arguments)]
pub async fn append_usage_log(
    firm_id: i64,
    credential_id: Option<i64>,
    user_id: Option<i64>,
    filing_package_id: Option<i64>,
    action: &str,
    outcome: &str,
    court_code: Option<&str>,
) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO certificate_usage_logs (
            firm_id, credential_id, user_id, filing_package_id, action, outcome, court_code, created_at
        ) VALUES ({firm_id}, {credential_id}, {user_id}, {filing_package_id}, {action}, {outcome}, {court_code}, NOW())"
    )
    .insert()
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(in crate::services::court_filing) async fn append_usage_log_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    credential_id: Option<i64>,
    user_id: Option<i64>,
    filing_package_id: Option<i64>,
    action: &str,
    outcome: &str,
    court_code: Option<&str>,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO certificate_usage_logs (
            firm_id, credential_id, user_id, filing_package_id, action, outcome, court_code, created_at
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, NOW())",
    )
    .bind(firm_id)
    .bind(credential_id)
    .bind(user_id)
    .bind(filing_package_id)
    .bind(action)
    .bind(outcome)
    .bind(court_code)
    .insert()
    .await?;
    Ok(())
}
