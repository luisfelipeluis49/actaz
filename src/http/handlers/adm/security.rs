use laravel::auth::{Auth, Authenticated};
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{InvalidInput, ValidRequest};
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    FirmSecurityPolicy, FirmSecurityPolicyPolicy, LEVEL_CONFIDENCIAL, LEVEL_NORMAL, LgpdGovernanceRecord, User,
    UserTwoFactor, record_activity,
};
use crate::services::security_hardening::{
    ensure_policy_row, generate_recovery_codes, generate_totp_secret, is_admin_in_firm, revoke_other_sessions,
    totp_uri, validate_password_for_user_firms, verify_totp_code,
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

#[laravel::input]
#[validate(authenticated)]
pub struct ChangePasswordInput {
    #[validate(required.message("Informe sua senha atual."))]
    pub current_password: Password,
    #[validate(required.message("Informe a nova senha."))]
    pub new_password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSecurityPolicyInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(required, one_of("normal", "confidencial"))]
    pub default_case_confidentiality_level: String,
    #[validate(required, one_of("normal", "confidencial"))]
    pub default_vault_confidentiality_level: String,
    #[validate(min_value(5), max_value(1440))]
    pub idle_timeout_minutes: Option<i32>,
    #[validate(min_value(1), max_value(720))]
    pub max_session_age_hours: Option<i32>,
    #[serde(default)]
    pub require_2fa_for_admins: bool,
    #[validate(required, min_value(8), max_value(128))]
    pub min_password_length: i32,
    #[serde(default)]
    pub require_password_complexity: bool,
    #[validate(required, max_length(255))]
    pub anpd_notification_deadline_text: String,
    #[validate(max_length(2000))]
    pub backups_note: Option<String>,
}

#[derive(Serialize)]
struct PostureCheck {
    key: &'static str,
    label: &'static str,
    ok: bool,
    detail: String,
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

pub async fn change_password(
    auth: Auth<User>,
    Authenticated(mut user): Authenticated<User>,
    input: ValidRequest<ChangePasswordInput>,
) -> laravel::Result<Redirect> {
    if auth.validate(&user.email, &input.current_password).await?.is_none() {
        let mut errors = InvalidInput::new();
        errors.add("current_password".to_string(), "Senha atual incorreta.".to_string());
        return Err(errors.into());
    }

    if let Err(msg) = validate_password_for_user_firms(user.id, input.new_password.as_str()).await? {
        let mut errors = InvalidInput::new();
        errors.add("new_password".to_string(), msg);
        return Err(errors.into());
    }

    update!(user {
        password: input.new_password.as_str(),
    })
    .await?;

    let current_sid = input.request().session().ok().map(|s| s.id().to_string());
    let _ = revoke_other_sessions(user.id, current_sid.as_deref()).await?;

    record_activity(
        None,
        Some(user.id),
        "auth.password_changed",
        Some("User"),
        Some(user.id),
        json!({}),
    )
    .await?;

    Ok(Redirect::to("/seguranca/2fa").with("status", "Senha atualizada e demais sessões encerradas."))
}

pub async fn show_policy(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmSecurityPolicyPolicy::view, ctx.firm.id).await?;
    let policy = ensure_policy_row(ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Adm/SecurityPolicy",
        props! {
            firm => ctx.firm,
            policy => policy,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn update_policy(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<UpdateSecurityPolicyInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmSecurityPolicyPolicy::manage, ctx.firm.id).await?;

    let _ = ensure_policy_row(ctx.firm.id).await?;
    let now = laravel::now().timestamp();
    let case_level = if input.default_case_confidentiality_level == LEVEL_NORMAL {
        LEVEL_NORMAL
    } else {
        LEVEL_CONFIDENCIAL
    };
    let vault_level = if input.default_vault_confidentiality_level == LEVEL_CONFIDENCIAL {
        LEVEL_CONFIDENCIAL
    } else {
        LEVEL_NORMAL
    };
    let backups_note = input
        .backups_note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    db::transaction(async |_| {
        let Some(mut locked) = FirmSecurityPolicy::query()
            .filter(FirmSecurityPolicy::firm_id.eq(ctx.firm.id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort(404));
        };
        if locked.revision != input.expected_revision {
            return Err(laravel::abort_with(
                409,
                "A política de segurança foi atualizada por outro administrador. Recarregue a página.",
            ));
        }
        let next_rev = locked.revision + 1;
        update!(locked {
            default_case_confidentiality_level: case_level.to_string(),
            default_vault_confidentiality_level: vault_level.to_string(),
            idle_timeout_minutes: input.idle_timeout_minutes,
            max_session_age_hours: input.max_session_age_hours,
            require_2fa_for_admins: input.require_2fa_for_admins,
            min_password_length: input.min_password_length,
            require_password_complexity: input.require_password_complexity,
            anpd_notification_deadline_text: input.anpd_notification_deadline_text.trim().to_string(),
            backups_note: backups_note,
            revision: next_rev,
            updated_at: now,
        })
        .await?;

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "security_policy.updated",
            Some("FirmSecurityPolicy"),
            Some(locked.id),
            json!({
                "require_2fa_for_admins": locked.require_2fa_for_admins,
                "idle_timeout_minutes": locked.idle_timeout_minutes,
                "max_session_age_hours": locked.max_session_age_hours,
                "default_case_confidentiality_level": locked.default_case_confidentiality_level,
            }),
        )
        .await?;
        Ok(())
    })
    .await?;

    Ok(Redirect::to("/adm/seguranca").with("status", "Política de segurança atualizada."))
}

pub async fn posture(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmSecurityPolicyPolicy::view, ctx.firm.id).await?;
    let policy = ensure_policy_row(ctx.firm.id).await?;
    let firm_id = ctx.firm.id;

    let admins_total = db::query!(
        "SELECT COUNT(*) FROM firm_user fu
         JOIN profiles p ON p.id = fu.profile_id
         WHERE fu.firm_id = {firm_id} AND fu.active = true AND fu.status = 'ativo' AND p.name = 'Administrator'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    let admins_with_2fa = db::query!(
        "SELECT COUNT(*) FROM firm_user fu
         JOIN profiles p ON p.id = fu.profile_id
         JOIN user_two_factor tfa ON tfa.user_id = fu.user_id AND tfa.enabled_at IS NOT NULL
         WHERE fu.firm_id = {firm_id} AND fu.active = true AND fu.status = 'ativo' AND p.name = 'Administrator'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    let open_incidents =
        db::query!("SELECT COUNT(*) FROM security_incidents WHERE firm_id = {firm_id} AND status != 'encerrado'")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);

    let latest_review = db::query!("SELECT MAX(reviewed_at) FROM access_reviews WHERE firm_id = {firm_id}")
        .scalar::<Option<Timestamp>>()
        .await?
        .flatten();
    let review_pending =
        latest_review.is_none_or(|ts| (laravel::now().timestamp().as_second() - ts.as_second()) > 90 * 86400);

    let gov = LgpdGovernanceRecord::query()
        .filter(LgpdGovernanceRecord::firm_id.eq(firm_id))
        .first()
        .await?;
    let today = crate::services::retention::today()?;
    let gov_needs_review = gov
        .as_ref()
        .and_then(|g| g.last_reviewed_on)
        .is_none_or(|d| crate::support::civil_periods::add_years_cc132(d, 1) < today);

    let checks = vec![
        PostureCheck {
            key: "require_2fa_for_admins",
            label: "2FA obrigatório para administradores",
            ok: policy.require_2fa_for_admins && admins_with_2fa == admins_total,
            detail: format!("{admins_with_2fa} de {admins_total} administradores com 2FA ativo."),
        },
        PostureCheck {
            key: "session_limits",
            label: "Limites de inatividade e duração máxima de sessão",
            ok: policy.idle_timeout_minutes.is_some() && policy.max_session_age_hours.is_some(),
            detail: format!(
                "Inatividade: {}; Máximo: {}.",
                policy
                    .idle_timeout_minutes
                    .map(|m| format!("{m} min"))
                    .unwrap_or_else(|| "não configurado".to_string()),
                policy
                    .max_session_age_hours
                    .map(|h| format!("{h} h"))
                    .unwrap_or_else(|| "não configurado".to_string()),
            ),
        },
        PostureCheck {
            key: "key_rotation",
            label: "Rotação de chaves criptográficas",
            ok: policy.last_key_rotation_at.is_some(),
            detail: policy
                .last_key_rotation_at
                .map(|ts| format!("Última rotação registrada em {}.", ts))
                .unwrap_or_else(|| "Nenhuma rotação registrada neste ambiente.".to_string()),
        },
        PostureCheck {
            key: "backups",
            label: "Registro de rotina de backups",
            ok: policy.backups_note.as_deref().is_some_and(|n| !n.trim().is_empty()),
            detail: policy
                .backups_note
                .clone()
                .unwrap_or_else(|| "Nenhuma observação de backup registrada.".to_string()),
        },
        PostureCheck {
            key: "access_review",
            label: "Revisão periódica de acessos (90 dias)",
            ok: !review_pending,
            detail: if review_pending {
                "Revisão de acessos pendente ou vencida.".to_string()
            } else {
                "Revisão de acessos em dia.".to_string()
            },
        },
        PostureCheck {
            key: "open_incidents",
            label: "Incidentes de segurança em aberto",
            ok: open_incidents == 0,
            detail: format!("{open_incidents} incidente(s) em aberto."),
        },
        PostureCheck {
            key: "governance_review",
            label: "Revisão anual de Governança LGPD / RIPD",
            ok: !gov_needs_review,
            detail: if gov_needs_review {
                "Revisão de governança pendente ou vencida (> 12 meses).".to_string()
            } else {
                "Governança LGPD revisada nos últimos 12 meses.".to_string()
            },
        },
    ];

    Ok(inertia::render(
        "Erp/Adm/SecurityPosture",
        props! {
            firm => ctx.firm,
            checks => checks,
            open_incidents => open_incidents,
            review_pending => review_pending,
            gov_needs_review => gov_needs_review,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}
