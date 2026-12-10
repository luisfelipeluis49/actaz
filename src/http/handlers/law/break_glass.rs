use std::collections::HashSet;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::confidentiality::ConfidentialAccessRow;
use crate::models::{
    BreakGlassRequest, BreakGlassRequestPolicy, CaseMember, ConfidentialAccessLog, ConfidentialAccessLogPolicy,
    InAppNotification, LEVEL_CONFIDENCIAL, LegalCase, User, record_activity,
};

#[laravel::input]
#[validate(authenticated)]
pub struct RequestBreakGlassInput {
    #[validate(
        required.message("Informe a justificativa do acesso emergencial."),
        min_length(10).message("A justificativa deve ter pelo menos :min caracteres."),
        max_length(2000).message("Use no máximo :max caracteres.")
    )]
    pub justification: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DecideBreakGlassInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(min_value(1), max_value(72))]
    pub duration_hours: Option<i64>,
    #[validate(max_length(500))]
    pub note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RevokeBreakGlassInput {
    #[validate(required)]
    pub expected_revision: i64,
}

#[derive(Serialize)]
struct BreakGlassRow {
    id: i64,
    legal_case_id: i64,
    requester_user_id: i64,
    requester_name: String,
    justification: String,
    status: String,
    decided_by_name: Option<String>,
    decided_at: Option<Timestamp>,
    expires_at: Option<Timestamp>,
    is_expired: bool,
    revision: i64,
    created_at: Timestamp,
    can_decide: bool,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<RequestBreakGlassInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(BreakGlassRequestPolicy::request, ctx.firm.id).await?;

    let Some(legal_case) = LegalCase::query()
        .filter(LegalCase::firm_id.eq(ctx.firm.id) & LegalCase::id.eq(case_id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    if legal_case.is_sealed || legal_case.confidentiality_level != LEVEL_CONFIDENCIAL {
        return Err(laravel::abort(404));
    }

    let now = laravel::now().timestamp();
    let req = db::transaction(async |_| {
        db::query!(
            "UPDATE break_glass_requests SET status = 'expired', updated_at = {now}
             WHERE firm_id = {ctx.firm.id}
               AND legal_case_id = {legal_case.id}
               AND requester_user_id = {user.id}
               AND status = 'approved'
               AND expires_at IS NOT NULL
               AND expires_at <= NOW()"
        )
        .update()
        .await?;

        let existing_open = BreakGlassRequest::query()
            .filter(
                BreakGlassRequest::firm_id.eq(ctx.firm.id)
                    & BreakGlassRequest::legal_case_id.eq(legal_case.id)
                    & BreakGlassRequest::requester_user_id.eq(user.id)
                    & BreakGlassRequest::status.is_in(["pending", "approved"]),
            )
            .lock_for_update()
            .first()
            .await?;
        if existing_open.is_some() {
            return Err(laravel::abort_with(
                409,
                "Já existe uma solicitação ou acesso emergencial ativo para este processo.",
            ));
        }

        let req = create!(BreakGlassRequest {
            firm_id: ctx.firm.id,
            legal_case_id: legal_case.id,
            requester_user_id: user.id,
            justification_encrypted: input.justification.trim().to_string(),
            status: "pending".to_string(),
            revision: 1,
            created_at: now,
            updated_at: now,
        })
        .await?;

        notify_case_team(
            ctx.firm.id,
            &legal_case,
            "break_glass.requested",
            "Solicitação de acesso emergencial",
            &format!(
                "{} solicitou acesso emergencial ao processo #{}.",
                user.name, legal_case.id
            ),
            Some("/adm/acesso-emergencial"),
        )
        .await?;

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "break_glass.requested",
            Some("BreakGlassRequest"),
            Some(req.id),
            json!({ "legal_case_id": legal_case.id }),
        )
        .await?;

        Ok(req)
    })
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{}", req.legal_case_id))
        .with("status", "Solicitação de acesso emergencial enviada para aprovação."))
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let can_view_logs = ConfidentialAccessLogPolicy::view_firm(&user, ctx.firm.id).await;
    if !can_view_logs
        && !crate::models::FirmUser::user_has_permission(user.id, ctx.firm.id, "law.cases.view")
            .await
            .unwrap_or(false)
    {
        return Err(laravel::abort(403));
    }

    let requests = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(ctx.firm.id))
        .order_by(BreakGlassRequest::id.desc())
        .limit(100)
        .get()
        .await?;

    let now_secs = laravel::now().timestamp().as_second();
    let mut rows = Vec::with_capacity(requests.len());
    for r in requests {
        let can_decide = BreakGlassRequestPolicy::decide(&user, &r).await;
        if !can_view_logs && !can_decide && r.requester_user_id != user.id {
            continue;
        }
        let requester_name = User::find(r.requester_user_id)
            .await?
            .map(|u| u.name)
            .unwrap_or_else(|| "Usuário".to_string());
        let decided_by_name = match r.decided_by_user_id {
            Some(id) => User::find(id).await?.map(|u| u.name),
            None => None,
        };
        let is_expired = r.status == "approved" && r.expires_at.is_some_and(|e| e.as_second() <= now_secs);
        rows.push(BreakGlassRow {
            id: r.id,
            legal_case_id: r.legal_case_id,
            requester_user_id: r.requester_user_id,
            requester_name,
            justification: r.justification_encrypted.as_str().to_string(),
            status: if is_expired {
                "expired".to_string()
            } else {
                r.status.clone()
            },
            decided_by_name,
            decided_at: r.decided_at,
            expires_at: r.expires_at,
            is_expired,
            revision: r.revision,
            created_at: r.created_at,
            can_decide,
        });
    }

    let access_logs: Vec<ConfidentialAccessRow> = if can_view_logs {
        ConfidentialAccessLog::latest_for_firm(ctx.firm.id).await?
    } else {
        Vec::new()
    };

    Ok(inertia::render(
        "Erp/Adm/BreakGlass",
        props! {
            firm => ctx.firm,
            requests => rows,
            access_logs => access_logs,
            can_view_logs => can_view_logs,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn approve(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<DecideBreakGlassInput>,
) -> laravel::Result<Redirect> {
    decide(user, id, input, true).await
}

pub async fn reject(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<DecideBreakGlassInput>,
) -> laravel::Result<Redirect> {
    decide(user, id, input, false).await
}

async fn decide(user: User, id: i64, input: DecideBreakGlassInput, approve: bool) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let Some(req) = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(ctx.firm.id) & BreakGlassRequest::id.eq(id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    user.authorize(BreakGlassRequestPolicy::decide, &req).await?;

    let legal_case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(ctx.firm.id) & LegalCase::id.eq(req.legal_case_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if legal_case.is_sealed {
        return Err(laravel::abort_with(
            403,
            "Acesso emergencial não é permitido para processos em segredo de justiça.",
        ));
    }

    let now = laravel::now().timestamp();
    let duration_hours = input.duration_hours.unwrap_or(24);
    let expires_at = if approve {
        Some(Timestamp::from_second(now.as_second() + duration_hours * 3600).unwrap_or(now))
    } else {
        None
    };
    let next_status = if approve { "approved" } else { "rejected" };
    let note_enc = input
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string);

    let updated = db::transaction(async |_| {
        let Some(mut locked) = BreakGlassRequest::query()
            .filter(BreakGlassRequest::firm_id.eq(ctx.firm.id) & BreakGlassRequest::id.eq(id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort(404));
        };
        if locked.revision != input.expected_revision {
            return Err(laravel::abort_with(
                409,
                "A solicitação foi atualizada por outro usuário. Recarregue a página.",
            ));
        }
        if locked.status != "pending" {
            return Err(laravel::abort_with(409, "Esta solicitação já foi decidida."));
        }
        let next_rev = locked.revision + 1;
        update!(locked {
            status: next_status.to_string(),
            decided_by_user_id: Some(user.id),
            decided_at: Some(now),
            decision_note_encrypted: note_enc,
            expires_at: expires_at,
            revision: next_rev,
            updated_at: now,
        })
        .await?;

        let action = if approve {
            "break_glass.approved"
        } else {
            "break_glass.rejected"
        };
        InAppNotification::notify(
            ctx.firm.id,
            locked.requester_user_id,
            action,
            if approve {
                "Acesso emergencial aprovado"
            } else {
                "Acesso emergencial recusado"
            },
            &format!(
                "Sua solicitação de acesso emergencial ao processo #{} foi {}.",
                legal_case.id,
                if approve { "aprovada" } else { "recusada" }
            ),
            Some(&format!("/erp/juridico/cases/{}", legal_case.id)),
        )
        .await?;

        notify_case_team(
            ctx.firm.id,
            &legal_case,
            action,
            if approve {
                "Acesso emergencial concedido"
            } else {
                "Acesso emergencial recusado"
            },
            &format!(
                "{} {} acesso emergencial ao processo #{}.",
                user.name,
                if approve { "aprovou" } else { "recusou" },
                legal_case.id
            ),
            Some(&format!("/erp/juridico/cases/{}", legal_case.id)),
        )
        .await?;

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            action,
            Some("BreakGlassRequest"),
            Some(locked.id),
            json!({
                "legal_case_id": legal_case.id,
                "requester_user_id": locked.requester_user_id,
                "duration_hours": if approve { Some(duration_hours) } else { None },
            }),
        )
        .await?;

        Ok(locked)
    })
    .await?;

    let msg = if updated.status == "approved" {
        "Acesso emergencial aprovado."
    } else {
        "Acesso emergencial recusado."
    };
    Ok(Redirect::to("/adm/acesso-emergencial").with("status", msg))
}

pub async fn revoke(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<RevokeBreakGlassInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let Some(req) = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(ctx.firm.id) & BreakGlassRequest::id.eq(id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    user.authorize(BreakGlassRequestPolicy::decide, &req).await?;

    let legal_case_id = db::transaction(async |_| {
        let Some(mut locked) = BreakGlassRequest::query()
            .filter(BreakGlassRequest::firm_id.eq(ctx.firm.id) & BreakGlassRequest::id.eq(id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort(404));
        };
        if locked.revision != input.expected_revision {
            return Err(laravel::abort_with(
                409,
                "A solicitação foi atualizada por outro usuário. Recarregue a página.",
            ));
        }
        // Only a live grant (or a request still pending) can be revoked; terminal states never move again.
        if locked.status != "approved" && locked.status != "pending" {
            return Err(laravel::abort_with(409, "Esta solicitação já foi encerrada."));
        }
        let now = laravel::now().timestamp();
        let next_rev = locked.revision + 1;
        let legal_case_id = locked.legal_case_id;
        update!(locked {
            status: "revoked".to_string(),
            revision: next_rev,
            updated_at: now,
        })
        .await?;

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "break_glass.revoked",
            Some("BreakGlassRequest"),
            Some(locked.id),
            json!({ "legal_case_id": legal_case_id }),
        )
        .await?;
        Ok(legal_case_id)
    })
    .await?;
    let _ = legal_case_id;

    Ok(Redirect::to("/adm/acesso-emergencial").with("status", "Acesso emergencial revogado."))
}

pub async fn mark_notification_read(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE in_app_notifications SET read_at = {now}
         WHERE firm_id = {ctx.firm.id} AND user_id = {user.id} AND id = {id} AND read_at IS NULL"
    )
    .update()
    .await?;
    Ok(Redirect::back())
}

async fn notify_case_team(
    firm_id: i64,
    legal_case: &LegalCase,
    kind: &str,
    title: &str,
    body: &str,
    link_url: Option<&str>,
) -> laravel::Result<()> {
    let mut recipients = HashSet::new();
    if let Some(resp_id) = legal_case.responsible_user_id {
        recipients.insert(resp_id);
    }
    for m in CaseMember::for_case(legal_case.id).await? {
        recipients.insert(m.user_id);
    }
    for uid in recipients {
        InAppNotification::notify(firm_id, uid, kind, title, body, link_url).await?;
    }
    Ok(())
}
