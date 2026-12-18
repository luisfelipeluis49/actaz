use laravel::auth::{Auth, Authenticated};
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{InvalidInput, ValidRequest};
use serde_json::json;

use crate::models::{FirmSecurityPolicy, User, UserTwoFactor, record_activity};
use crate::services::security_hardening::{
    generate_recovery_codes, generate_totp_secret, is_admin_in_firm, revoke_other_sessions, totp_uri, verify_totp_code,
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

pub async fn start_two_factor(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<StartTwoFactorInput>,
) -> laravel::Result<Redirect> {
    if auth.validate(&user.email, &input.current_password).await?.is_none() {
        let mut errors = InvalidInput::new();
        errors.add("current_password".to_string(), "Senha atual incorreta.".to_string());
        return Err(errors.into());
    }

    let secret = generate_totp_secret();
    let (plain_codes, hashes) = generate_recovery_codes();
    let hashes_json = serde_json::to_string(&hashes).unwrap_or_else(|_| "[]".to_string());
    let now = laravel::now().timestamp();
    let user_id = user.id;

    db::transaction(async |_| {
        if let Some(mut existing) = UserTwoFactor::query()
            .filter(UserTwoFactor::user_id.eq(user_id))
            .lock_for_update()
            .first()
            .await?
        {
            if existing.enabled_at.is_some() {
                return Err(laravel::abort_with(
                    409,
                    "A autenticação em duas etapas já está ativa. Desative-a antes de gerar uma nova chave.",
                ));
            }
            update!(existing {
                totp_secret_encrypted: secret.clone(),
                recovery_codes_hashes_encrypted: hashes_json.clone(),
                enabled_at: None::<Timestamp>,
                failed_attempts: 0,
                locked_until: None::<Timestamp>,
                last_used_step: None::<i64>,
                updated_at: now,
            })
            .await?;
        } else {
            create!(UserTwoFactor {
                user_id,
                totp_secret_encrypted: secret.clone(),
                recovery_codes_hashes_encrypted: hashes_json.clone(),
                failed_attempts: 0,
                created_at: now,
                updated_at: now,
            })
            .await?;
        }
        Ok(())
    })
    .await?;

    if let Ok(session) = input.request().session() {
        session.put("two_factor_recovery_codes_once", plain_codes);
    }

    Ok(Redirect::to("/seguranca/2fa").with("status", "Confirme o código gerado no aplicativo autenticador."))
}

pub async fn confirm_two_factor(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<ConfirmTwoFactorInput>,
) -> laravel::Result<Redirect> {
    let now = laravel::now().timestamp();
    let now_secs = now.as_second();
    let user_id = user.id;

    let step = db::transaction(async |_| {
        let Some(mut row) = UserTwoFactor::query()
            .filter(UserTwoFactor::user_id.eq(user_id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort_with(422, "Inicie a configuração do 2FA primeiro."));
        };

        let Some(step) = verify_totp_code(row.totp_secret_encrypted.as_str(), &input.code, now_secs, None) else {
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

    let current_sid = input.request().session().ok().map(|s| s.id().to_string());
    let _ = revoke_other_sessions(user_id, current_sid.as_deref()).await?;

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

pub async fn disable_two_factor(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<DisableTwoFactorInput>,
) -> laravel::Result<Redirect> {
    if auth.validate(&user.email, &input.current_password).await?.is_none() {
        let mut errors = InvalidInput::new();
        errors.add("current_password".to_string(), "Senha atual incorreta.".to_string());
        return Err(errors.into());
    }

    let active_firms = db::query!(
        "SELECT firm_id FROM firm_user
         WHERE user_id = {user.id} AND active = true AND status = 'ativo' AND removed_at IS NULL"
    )
    .select_as::<(i64,)>()
    .await?;
    for (firm_id,) in active_firms {
        if let Some(policy) = FirmSecurityPolicy::for_firm(firm_id).await?
            && policy.require_2fa_for_admins
            && is_admin_in_firm(user.id, firm_id).await?
        {
            let mut errors = InvalidInput::new();
            errors.add(
                "current_password".to_string(),
                "A política do escritório exige 2FA ativo para administradores.".to_string(),
            );
            return Err(errors.into());
        }
    }

    db::query!("DELETE FROM user_two_factor WHERE user_id = {user.id}")
        .delete()
        .await?;
    let current_sid = input.request().session().ok().map(|s| s.id().to_string());
    let _ = revoke_other_sessions(user.id, current_sid.as_deref()).await?;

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
