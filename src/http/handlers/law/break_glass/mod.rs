use std::collections::HashSet;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

mod decision;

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

    let justification = input.justification.trim().to_string();
    let req =
        db::transaction(async |_| create_request(&user, ctx.firm.id, &legal_case, justification.clone()).await).await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{}", req.legal_case_id))
        .with("status", "Solicitação de acesso emergencial enviada para aprovação."))
}

/// Expires the requester's lapsed grants, rejects a duplicate open request and files the new one.
async fn create_request(
    user: &User,
    firm_id: i64,
    legal_case: &LegalCase,
    justification: String,
) -> laravel::Result<BreakGlassRequest> {
    let now = laravel::now().timestamp();
    expire_lapsed_grants(user, firm_id, legal_case.id, now).await?;
    ensure_no_open_request(user, firm_id, legal_case.id).await?;
    let req = create!(BreakGlassRequest {
        firm_id: firm_id,
        legal_case_id: legal_case.id,
        requester_user_id: user.id,
        justification_encrypted: justification,
        status: "pending".to_string(),
        revision: 1,
        created_at: now,
        updated_at: now,
    })
    .await?;
    let message = format!(
        "{} solicitou acesso emergencial ao processo #{}.",
        user.name, legal_case.id
    );
    let title = "Solicitação de acesso emergencial";
    let link = Some("/adm/acesso-emergencial");
    notify_case_team(firm_id, legal_case, "break_glass.requested", title, &message, link).await?;
    let details = json!({ "legal_case_id": legal_case.id });
    let (subject, actor) = (Some("BreakGlassRequest"), Some(user.id));
    record_activity(
        Some(firm_id),
        actor,
        "break_glass.requested",
        subject,
        Some(req.id),
        details,
    )
    .await?;
    Ok(req)
}

async fn expire_lapsed_grants(user: &User, firm_id: i64, case_id: i64, now: Timestamp) -> laravel::Result<()> {
    db::query!(
        "UPDATE break_glass_requests SET status = 'expired', updated_at = {now}
         WHERE firm_id = {firm_id}
           AND legal_case_id = {case_id}
           AND requester_user_id = {user.id}
           AND status = 'approved'
           AND expires_at IS NOT NULL
           AND expires_at <= NOW()"
    )
    .update()
    .await?;
    Ok(())
}

async fn ensure_no_open_request(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<()> {
    let existing_open = BreakGlassRequest::query()
        .filter(
            BreakGlassRequest::firm_id.eq(firm_id)
                & BreakGlassRequest::legal_case_id.eq(case_id)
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
    Ok(())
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

    let rows = visible_rows(&user, ctx.firm.id, can_view_logs).await?;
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

async fn visible_rows(user: &User, firm_id: i64, can_view_logs: bool) -> laravel::Result<Vec<BreakGlassRow>> {
    let requests = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(firm_id))
        .order_by(BreakGlassRequest::id.desc())
        .limit(100)
        .get()
        .await?;
    let now_secs = laravel::now().timestamp().as_second();
    let mut rows = Vec::with_capacity(requests.len());
    for r in requests {
        let can_decide = BreakGlassRequestPolicy::decide(user, &r).await;
        if !can_view_logs && !can_decide && r.requester_user_id != user.id {
            continue;
        }
        rows.push(request_row(r, can_decide, now_secs).await?);
    }
    Ok(rows)
}

async fn request_row(r: BreakGlassRequest, can_decide: bool, now_secs: i64) -> laravel::Result<BreakGlassRow> {
    let requester_name = User::find(r.requester_user_id)
        .await?
        .map(|u| u.name)
        .unwrap_or_else(|| "Usuário".to_string());
    let decided_by_name = match r.decided_by_user_id {
        Some(id) => User::find(id).await?.map(|u| u.name),
        None => None,
    };
    let is_expired = r.status == "approved" && r.expires_at.is_some_and(|e| e.as_second() <= now_secs);
    Ok(BreakGlassRow {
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
    })
}

pub async fn approve(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<DecideBreakGlassInput>,
) -> laravel::Result<Redirect> {
    decision::decide(user, id, input, true).await
}

pub async fn reject(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<DecideBreakGlassInput>,
) -> laravel::Result<Redirect> {
    decision::decide(user, id, input, false).await
}

async fn find_request(firm_id: i64, id: i64) -> laravel::Result<BreakGlassRequest> {
    BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(firm_id) & BreakGlassRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Re-reads the request under a row lock and rejects concurrent edits.
async fn lock_request(firm_id: i64, id: i64, expected_revision: i64) -> laravel::Result<BreakGlassRequest> {
    let Some(locked) = BreakGlassRequest::query()
        .filter(BreakGlassRequest::firm_id.eq(firm_id) & BreakGlassRequest::id.eq(id))
        .lock_for_update()
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    if locked.revision != expected_revision {
        return Err(laravel::abort_with(
            409,
            "A solicitação foi atualizada por outro usuário. Recarregue a página.",
        ));
    }
    Ok(locked)
}

pub async fn revoke(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<RevokeBreakGlassInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = find_request(ctx.firm.id, id).await?;
    user.authorize(BreakGlassRequestPolicy::decide, &req).await?;

    db::transaction(async |_| {
        let mut locked = lock_request(ctx.firm.id, id, input.expected_revision).await?;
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
        let details = json!({ "legal_case_id": legal_case_id });
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "break_glass.revoked",
            Some("BreakGlassRequest"),
            Some(locked.id),
            details,
        )
        .await?;
        Ok(())
    })
    .await?;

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
