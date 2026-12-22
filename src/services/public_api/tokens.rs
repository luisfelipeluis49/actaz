use std::sync::{Arc, RwLock};

use laravel::db;
use laravel::model::create;
use laravel::str;
use laravel::time::{Dates, ToSpan};
use laravel::validation::InvalidInput;
use serde_json::json;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::models::{FirmUser, PersonalAccessToken, User, record_activity};

use super::scopes::{ScopeValidationError, effective_scopes, validate_requested_scopes};

pub const TOKEN_HEADER_PREFIX: &str = "actaz_pat_";
pub const DEFAULT_EXPIRY_DAYS: i64 = 90;
pub const MAX_EXPIRY_DAYS: i64 = 365;
pub const PER_TOKEN_RATE_LIMIT_PER_MINUTE: u32 = 120;
pub const PER_FIRM_RATE_LIMIT_PER_MINUTE: u32 = 600;

#[derive(Clone, Default)]
pub struct PublicApiRateLimitOverride(pub Arc<RwLock<Option<(u32, u32)>>>);

impl PublicApiRateLimitOverride {
    pub fn set(&self, per_token: u32, per_firm: u32) {
        if let Ok(mut guard) = self.0.write() {
            *guard = Some((per_token, per_firm));
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.0.write() {
            *guard = None;
        }
    }

    pub fn limits(&self) -> (u32, u32) {
        self.0
            .read()
            .ok()
            .and_then(|g| *g)
            .unwrap_or((PER_TOKEN_RATE_LIMIT_PER_MINUTE, PER_FIRM_RATE_LIMIT_PER_MINUTE))
    }
}

pub struct IssuedToken {
    pub token: PersonalAccessToken,
    pub plaintext: String,
}

#[derive(Clone, Debug)]
pub struct AuthenticatedToken {
    pub token_id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    pub token_scopes: Vec<String>,
    pub effective_scopes: Vec<String>,
}

impl AuthenticatedToken {
    pub fn has_scope(&self, scope: &str) -> bool {
        self.effective_scopes.iter().any(|s| s == scope)
    }
}

pub fn generate_raw_token() -> (String, String, String) {
    let prefix = str::random(12);
    let secret = str::random(48);
    let plaintext = format!("{TOKEN_HEADER_PREFIX}{prefix}_{secret}");
    let hash = sha256_hex(&plaintext);
    (plaintext, prefix, hash)
}

pub fn sha256_hex(input: &str) -> String {
    hex::encode(Sha256::digest(input.as_bytes()))
}

pub fn parse_prefix(plaintext: &str) -> Option<&str> {
    let rest = plaintext.strip_prefix(TOKEN_HEADER_PREFIX)?;
    let (prefix, secret) = rest.split_once('_')?;
    if prefix.is_empty() || prefix.len() > 24 || secret.is_empty() {
        return None;
    }
    Some(prefix)
}

pub fn verify_hash(stored_hex: &str, plaintext: &str) -> bool {
    let computed = sha256_hex(plaintext);
    stored_hex.len() == computed.len() && bool::from(stored_hex.as_bytes().ct_eq(computed.as_bytes()))
}

pub async fn create_token(
    firm_id: i64,
    user_id: i64,
    name: &str,
    requested_scopes: &[String],
    expires_in_days: Option<i64>,
) -> laravel::Result<IssuedToken> {
    let membership = FirmUser::active_in_firm(user_id, firm_id)
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    let permissions = membership.permission_keys().await?;
    let scopes = check_scopes(requested_scopes, &permissions)?;
    let days = validate_expiry_days(expires_in_days)?;
    let (plaintext, prefix, token_hash) = generate_raw_token();
    let expires_at = laravel::now().plus(days.days()).timestamp();

    let token = create!(PersonalAccessToken {
        firm_id,
        user_id,
        name: name.trim().to_string(),
        token_prefix: prefix.clone(),
        token_hash,
        scopes: json!(scopes),
        expires_at,
        last_used_at: None,
        revoked_at: None,
    })
    .await?;
    let meta = json!({ "prefix": prefix, "scopes": scopes, "expires_in_days": days });
    record_activity(
        Some(firm_id),
        Some(user_id),
        "api_token.created",
        Some("personal_access_token"),
        Some(token.id),
        meta,
    )
    .await?;
    Ok(IssuedToken { token, plaintext })
}

pub async fn rotate_token(firm_id: i64, actor_user_id: i64, token_id: i64) -> laravel::Result<IssuedToken> {
    let membership = FirmUser::active_in_firm(actor_user_id, firm_id)
        .await?
        .ok_or_else(|| laravel::abort(403))?;
    let permissions = membership.permission_keys().await?;
    let (plaintext, prefix, token_hash) = generate_raw_token();
    let updated = apply_rotation(firm_id, actor_user_id, token_id, &permissions, &prefix, &token_hash).await?;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "api_token.rotated",
        Some("personal_access_token"),
        Some(updated.id),
        json!({ "prefix": prefix }),
    )
    .await?;
    Ok(IssuedToken {
        token: updated,
        plaintext,
    })
}

async fn apply_rotation(
    firm_id: i64,
    actor_user_id: i64,
    token_id: i64,
    permissions: &[String],
    prefix: &str,
    token_hash: &str,
) -> laravel::Result<PersonalAccessToken> {
    let now_ts = laravel::now().timestamp();
    db::transaction(async |tx| {
        let row = tx
            .query("SELECT * FROM personal_access_tokens WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(token_id)
            .select_one_as::<PersonalAccessToken>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        ensure_rotatable(&row, actor_user_id, permissions)?;
        tx.query(
            "UPDATE personal_access_tokens
             SET token_prefix = $1, token_hash = $2, updated_at = $3
             WHERE firm_id = $4 AND id = $5
             RETURNING *",
        )
        .bind(prefix)
        .bind(token_hash)
        .bind(now_ts)
        .bind(firm_id)
        .bind(token_id)
        .select_one_as::<PersonalAccessToken>()
        .await?
        .ok_or_else(|| laravel::abort(404))
    })
    .await
}

pub async fn revoke_token(firm_id: i64, actor_user_id: i64, token_id: i64) -> laravel::Result<PersonalAccessToken> {
    let is_admin = FirmUser::user_has_permission(actor_user_id, firm_id, "adm.users.manage").await?;
    let (token, newly_revoked) = apply_revocation(firm_id, actor_user_id, token_id, is_admin).await?;
    if newly_revoked {
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "api_token.revoked",
            Some("personal_access_token"),
            Some(token.id),
            json!({ "prefix": token.token_prefix }),
        )
        .await?;
    }
    Ok(token)
}

async fn apply_revocation(
    firm_id: i64,
    actor_user_id: i64,
    token_id: i64,
    is_admin: bool,
) -> laravel::Result<(PersonalAccessToken, bool)> {
    let now_ts = laravel::now().timestamp();
    db::transaction(async |tx| {
        let row = tx
            .query("SELECT * FROM personal_access_tokens WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(token_id)
            .select_one_as::<PersonalAccessToken>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if row.user_id != actor_user_id && !is_admin {
            return Err(laravel::abort(404));
        }
        if row.revoked_at.is_some() {
            return Ok((row, false));
        }
        let updated = tx
            .query(
                "UPDATE personal_access_tokens SET revoked_at = $1, updated_at = $1
                 WHERE firm_id = $2 AND id = $3 RETURNING *",
            )
            .bind(now_ts)
            .bind(firm_id)
            .bind(token_id)
            .select_one_as::<PersonalAccessToken>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        Ok((updated, true))
    })
    .await
}

pub async fn revoke_all_for_member(firm_id: i64, user_id: i64) -> laravel::Result<u64> {
    let now_ts = laravel::now().timestamp();
    db::query!(
        "UPDATE personal_access_tokens
         SET revoked_at = {now_ts}, updated_at = {now_ts}
         WHERE firm_id = {firm_id} AND user_id = {user_id} AND revoked_at IS NULL"
    )
    .update()
    .await
}

pub async fn authenticate_bearer(raw_token: &str) -> laravel::Result<Option<AuthenticatedToken>> {
    let Some(prefix) = parse_prefix(raw_token) else {
        return Ok(None);
    };
    let candidates = PersonalAccessToken::query()
        .filter(PersonalAccessToken::token_prefix.eq(prefix))
        .get()
        .await?;
    let Some(token) = candidates.into_iter().find(|t| verify_hash(&t.token_hash, raw_token)) else {
        return Ok(None);
    };
    let now_ts = laravel::now().timestamp();
    if !token.is_active(now_ts) {
        return Ok(None);
    }
    let Some(membership) = FirmUser::active_in_firm(token.user_id, token.firm_id).await? else {
        return Ok(None);
    };
    let Some(user) = User::find(token.user_id).await? else {
        return Ok(None);
    };
    if user.deleted_at.is_some() {
        return Ok(None);
    }
    let permissions = membership.permission_keys().await?;
    let token_scopes = token.scope_list();
    let active_scopes = effective_scopes(&token_scopes, &permissions);

    Ok(Some(AuthenticatedToken {
        token_id: token.id,
        firm_id: token.firm_id,
        user_id: token.user_id,
        token_scopes,
        effective_scopes: active_scopes,
    }))
}

pub async fn touch_last_used(firm_id: i64, token_id: i64) -> laravel::Result<()> {
    let now_ts = laravel::now().timestamp();
    db::query!(
        "UPDATE personal_access_tokens SET last_used_at = {now_ts} WHERE firm_id = {firm_id} AND id = {token_id}"
    )
    .update()
    .await?;
    Ok(())
}

fn ensure_rotatable(row: &PersonalAccessToken, actor_user_id: i64, permissions: &[String]) -> laravel::Result<()> {
    if row.user_id != actor_user_id {
        return Err(laravel::abort(404));
    }
    if row.revoked_at.is_some() {
        return Err(field_error("token", "Não é possível rotacionar um token revogado."));
    }
    if row.expires_at <= laravel::now().timestamp() {
        return Err(field_error(
            "token",
            "Tokens expirados não podem ser rotacionados. Crie um novo token.",
        ));
    }
    check_scopes(&row.scope_list(), permissions)?;
    Ok(())
}

fn check_scopes(requested: &[String], permissions: &[String]) -> laravel::Result<Vec<String>> {
    match validate_requested_scopes(requested, permissions) {
        Ok(scopes) => Ok(scopes),
        Err(ScopeValidationError::Forbidden(_)) => Err(laravel::abort(403)),
        Err(ScopeValidationError::Invalid(msg)) => Err(field_error("scopes", &msg)),
    }
}

fn validate_expiry_days(expires_in_days: Option<i64>) -> laravel::Result<i64> {
    let days = expires_in_days.unwrap_or(DEFAULT_EXPIRY_DAYS);
    if !(1..=MAX_EXPIRY_DAYS).contains(&days) {
        return Err(field_error(
            "expires_in_days",
            "A validade do token deve ficar entre 1 e 365 dias.",
        ));
    }
    Ok(days)
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}
