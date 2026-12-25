use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    FirmSecurityPolicy, FirmSecurityPolicyPolicy, LEVEL_CONFIDENCIAL, LEVEL_NORMAL, LgpdGovernanceRecord, User,
    record_activity,
};
use crate::services::security_hardening::ensure_policy_row;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSecurityPolicyInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(required, one_of(["normal", "confidencial"]))]
    pub default_case_confidentiality_level: String,
    #[validate(required, one_of(["normal", "confidencial"]))]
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

pub async fn show_policy(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmSecurityPolicyPolicy::view, ctx.firm.id).await?;
    let policy = ensure_policy_row(ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Adm/SecurityPolicy",
        props! {
            firm => ctx.firm,
            policy => policy,
            session_lifetime_minutes => laravel::config().session.lifetime.as_secs() / 60,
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
    persist_policy_update(&user, ctx.firm.id, &input).await?;

    Ok(Redirect::to("/adm/seguranca").with("status", "Política de segurança atualizada."))
}

/// Maps the submitted levels to their stored values and trims the optional backup note.
fn normalised_policy_fields(input: &UpdateSecurityPolicyInput) -> (&'static str, &'static str, Option<String>) {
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
    (case_level, vault_level, backups_note)
}

/// Locks the firm's policy row and rejects a stale revision (must run inside the transaction).
async fn lock_policy_at_revision(firm_id: i64, expected_revision: i64) -> laravel::Result<FirmSecurityPolicy> {
    let Some(locked) = FirmSecurityPolicy::query()
        .filter(FirmSecurityPolicy::firm_id.eq(firm_id))
        .lock_for_update()
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    if locked.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "A política de segurança foi atualizada por outro administrador. Recarregue a página.",
        ));
    }
    Ok(locked)
}

async fn persist_policy_update(user: &User, firm_id: i64, input: &UpdateSecurityPolicyInput) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let (case_level, vault_level, backups_note) = normalised_policy_fields(input);

    db::transaction(async |_| {
        let mut locked = lock_policy_at_revision(firm_id, input.expected_revision).await?;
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

        record_policy_update(user, firm_id, &locked).await?;
        Ok(())
    })
    .await?;
    Ok(())
}

async fn record_policy_update(user: &User, firm_id: i64, locked: &FirmSecurityPolicy) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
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
}

pub async fn posture(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmSecurityPolicyPolicy::view, ctx.firm.id).await?;
    let policy = ensure_policy_row(ctx.firm.id).await?;
    let firm_id = ctx.firm.id;

    let (admins_total, admins_with_2fa) = admin_2fa_counts(firm_id).await?;
    let open_incidents =
        db::query!("SELECT COUNT(*) FROM security_incidents WHERE firm_id = {firm_id} AND status != 'encerrado'")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    let review_pending = access_review_pending(firm_id).await?;
    let gov_needs_review = governance_review_pending(firm_id).await?;

    let mut checks = admin_checks(&policy, admins_with_2fa, admins_total);
    checks.extend(policy_checks(&policy));
    checks.extend(activity_checks(review_pending, open_incidents, gov_needs_review));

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

/// Returns (active administrators, administrators with an enabled 2FA).
async fn admin_2fa_counts(firm_id: i64) -> laravel::Result<(i64, i64)> {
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
    Ok((admins_total, admins_with_2fa))
}

/// Access reviews must happen at least every 90 days.
async fn access_review_pending(firm_id: i64) -> laravel::Result<bool> {
    let latest_review = db::query!("SELECT MAX(reviewed_at) FROM access_reviews WHERE firm_id = {firm_id}")
        .scalar::<Option<Timestamp>>()
        .await?
        .flatten();
    Ok(latest_review.is_none_or(|ts| (laravel::now().timestamp().as_second() - ts.as_second()) > 90 * 86400))
}

/// LGPD governance record must be reviewed at least once a year.
async fn governance_review_pending(firm_id: i64) -> laravel::Result<bool> {
    let gov = LgpdGovernanceRecord::query()
        .filter(LgpdGovernanceRecord::firm_id.eq(firm_id))
        .first()
        .await?;
    let today = crate::services::retention::today()?;
    Ok(gov
        .as_ref()
        .and_then(|g| g.last_reviewed_on)
        .is_none_or(|d| crate::support::civil_periods::add_years_cc132(d, 1) < today))
}

fn admin_checks(policy: &FirmSecurityPolicy, admins_with_2fa: i64, admins_total: i64) -> Vec<PostureCheck> {
    vec![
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
    ]
}

fn key_rotation_detail(policy: &FirmSecurityPolicy) -> String {
    match (policy.last_key_rotation_at, policy.last_key_rotation_skipped) {
        (None, _) => "Nenhuma rotação registrada neste ambiente.".to_string(),
        (Some(at), 0) => format!("Última rotação registrada em {at}."),
        (Some(at), skipped) => format!(
            "A rotação de {at} ficou incompleta: {skipped} valor(es) de toda a instalação ficaram de fora. Fale com o suporte."
        ),
    }
}

fn policy_checks(policy: &FirmSecurityPolicy) -> Vec<PostureCheck> {
    vec![
        PostureCheck {
            key: "key_rotation",
            label: "Rotação de chaves criptográficas",
            ok: policy.last_key_rotation_at.is_some() && policy.last_key_rotation_skipped == 0,
            detail: key_rotation_detail(policy),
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
    ]
}

fn activity_checks(review_pending: bool, open_incidents: i64, gov_needs_review: bool) -> Vec<PostureCheck> {
    vec![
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
    ]
}
