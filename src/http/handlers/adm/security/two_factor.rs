use laravel::auth::{Auth, Authenticated};
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{InvalidInput, ValidRequest};
use serde_json::json;

use crate::models::{FirmSecurityPolicy, FirmUser, User, UserTwoFactor, record_activity};
use crate::services::security_hardening::{
    REMEMBERED_BY, generate_recovery_codes, generate_totp_secret, is_admin_in_firm, revoke_other_sessions, totp_uri,
    verify_totp_code,
};

#[laravel::input]
#[validate(authenticated)]
pub struct StartTwoFactorInput {
    #[validate(required.message("Informe sua senha atual."))]
    pub current_password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmTwoFactorInput {
    #[validate(required.message("Informe o código do aplicativo autenticador."))]
    pub code: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DisableTwoFactorInput {
    #[validate(required.message("Informe sua senha atual."))]
    pub current_password: Password,
}

pub async fn show_two_factor(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let tfa = UserTwoFactor::query()
        .filter(UserTwoFactor::user_id.eq(user.id))
        .first()
        .await?;
    let enabled = tfa.as_ref().is_some_and(|r| r.enabled_at.is_some());
    let pending_secret = tfa
        .as_ref()
        .filter(|r| r.enabled_at.is_none())
        .map(|r| r.totp_secret_encrypted.as_str().to_string());
    let pending_uri = pending_secret.as_deref().map(|s| totp_uri(&user.email, s));
    let recovery_codes = request
        .session()
        .ok()
        .and_then(|s| s.get::<Vec<String>>("two_factor_recovery_codes_once"));

    Ok(inertia::render(
        "Auth/TwoFactorSettings",
        props! {
            enabled => enabled,
            pending_secret => pending_secret,
            pending_uri => pending_uri,
            recovery_codes => recovery_codes,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

/// Re-checks the current password before any change to the second factor.
async fn ensure_current_password(auth: &Auth<User>, user: &User, password: &Password) -> laravel::Result<()> {
    if auth.validate(&user.email, password).await?.is_none() {
        let mut errors = InvalidInput::new();
        errors.add("current_password".to_string(), "Senha atual incorreta.".to_string());
        return Err(errors.into());
    }
    Ok(())
}

pub async fn start_two_factor(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<StartTwoFactorInput>,
) -> laravel::Result<Redirect> {
    ensure_current_password(&auth, &user, &input.current_password).await?;

    let secret = generate_totp_secret();
    let (plain_codes, hashes) = generate_recovery_codes();
    let hashes_json = serde_json::to_string(&hashes).unwrap_or_else(|_| "[]".to_string());
    let now = laravel::now().timestamp();
    store_pending_secret(user.id, secret, hashes_json, now).await?;

    if let Ok(session) = input.request().session() {
        session.put("two_factor_recovery_codes_once", plain_codes);
    }

    Ok(Redirect::to("/seguranca/2fa").with("status", "Confirme o código gerado no aplicativo autenticador."))
}

/// Stores a new unconfirmed secret; refused while the second factor is already active.
async fn store_pending_secret(
    user_id: i64,
    secret: String,
    hashes_json: String,
    now: Timestamp,
) -> laravel::Result<()> {
    db::transaction(async |_| {
        let existing = UserTwoFactor::query()
            .filter(UserTwoFactor::user_id.eq(user_id))
            .lock_for_update()
            .first()
            .await?;
        match existing {
            Some(existing) => replace_pending_secret(existing, secret.clone(), hashes_json.clone(), now).await,
            None => insert_pending_secret(user_id, secret.clone(), hashes_json.clone(), now).await,
        }
    })
    .await
}

async fn insert_pending_secret(
    user_id: i64,
    secret: String,
    hashes_json: String,
    now: Timestamp,
) -> laravel::Result<()> {
    create!(UserTwoFactor {
        user_id,
        totp_secret_encrypted: secret,
        recovery_codes_hashes_encrypted: hashes_json,
        failed_attempts: 0,
        created_at: now,
        updated_at: now,
    })
    .await?;
    Ok(())
}

async fn replace_pending_secret(
    mut existing: UserTwoFactor,
    secret: String,
    hashes_json: String,
    now: Timestamp,
) -> laravel::Result<()> {
    if existing.enabled_at.is_some() {
        return Err(laravel::abort_with(
            409,
            "A autenticação em duas etapas já está ativa. Desative-a antes de gerar uma nova chave.",
        ));
    }
    update!(existing {
        totp_secret_encrypted: secret,
        recovery_codes_hashes_encrypted: hashes_json,
        enabled_at: None::<Timestamp>,
        failed_attempts: 0,
        locked_until: None::<Timestamp>,
        last_used_step: None::<i64>,
        updated_at: now,
    })
    .await
}

pub async fn confirm_two_factor(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<ConfirmTwoFactorInput>,
) -> laravel::Result<Redirect> {
    let now = laravel::now().timestamp();
    let user_id = user.id;
    let step = enable_two_factor(user_id, &input.code, now).await?;

    sign_out_other_devices(input.request(), user_id).await?;

    if let Ok(session) = input.request().session() {
        session.forget("two_factor_recovery_codes_once");
    }

    record_activity(
        None,
        Some(user_id),
        "auth.2fa_enabled",
        Some("User"),
        Some(user_id),
        json!({ "step": step }),
    )
    .await?;

    Ok(Redirect::to("/seguranca/2fa").with("status", "Autenticação em duas etapas ativada com sucesso."))
}

/// This device stays signed in, also when a remember cookie opened its session, but must tick "remember me" again.
async fn sign_out_other_devices(request: &Request, user_id: i64) -> laravel::Result<()> {
    let session = request.session()?;
    revoke_other_sessions(user_id, &session.id()).await?;
    session.forget(REMEMBERED_BY);
    // Without a current firm, the session would take the next remember token, which belongs to another device.
    if !session.exists("current_firm_id")
        && let Some(member) = FirmUser::active_for_user(user_id).await?
    {
        session.put("current_firm_id", member.firm_id);
    }
    Ok(())
}

/// Confirms the pending secret with a TOTP code and activates the second factor; returns the accepted step.
async fn enable_two_factor(user_id: i64, code: &str, now: Timestamp) -> laravel::Result<i64> {
    let step = db::transaction(async |_| {
        let Some(mut row) = UserTwoFactor::query()
            .filter(UserTwoFactor::user_id.eq(user_id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort_with(422, "Inicie a configuração do 2FA primeiro."));
        };

        let Some(step) = verify_totp_code(row.totp_secret_encrypted.as_str(), code, now.as_second(), None) else {
            let mut errors = InvalidInput::new();
            errors.add("code".to_string(), "Código TOTP inválido.".to_string());
            return Err(errors.into());
        };

        update!(row {
            enabled_at: Some(now),
            failed_attempts: 0,
            locked_until: None::<Timestamp>,
            last_used_step: Some(step),
            updated_at: now,
        })
        .await?;
        Ok(step)
    })
    .await?;
    Ok(step)
}

pub async fn disable_two_factor(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<DisableTwoFactorInput>,
) -> laravel::Result<Redirect> {
    ensure_current_password(&auth, &user, &input.current_password).await?;
    ensure_not_required_by_firm_policy(user.id).await?;

    db::query!("DELETE FROM user_two_factor WHERE user_id = {user.id}")
        .delete()
        .await?;
    sign_out_other_devices(input.request(), user.id).await?;

    record_activity(
        None,
        Some(user.id),
        "auth.2fa_disabled",
        Some("User"),
        Some(user.id),
        json!({}),
    )
    .await?;

    Ok(Redirect::to("/seguranca/2fa").with("status", "Autenticação em duas etapas desativada."))
}

/// Refuses to drop 2FA for an administrator of a firm whose policy requires it.
async fn ensure_not_required_by_firm_policy(user_id: i64) -> laravel::Result<()> {
    let active_firms = db::query!(
        "SELECT firm_id FROM firm_user
         WHERE user_id = {user_id} AND active = true AND status = 'ativo' AND removed_at IS NULL"
    )
    .select_as::<(i64,)>()
    .await?;
    for (firm_id,) in active_firms {
        if let Some(policy) = FirmSecurityPolicy::for_firm(firm_id).await?
            && policy.require_2fa_for_admins
            && is_admin_in_firm(user_id, firm_id).await?
        {
            let mut errors = InvalidInput::new();
            errors.add(
                "current_password".to_string(),
                "A política do escritório exige 2FA ativo para administradores.".to_string(),
            );
            return Err(errors.into());
        }
    }
    Ok(())
}
