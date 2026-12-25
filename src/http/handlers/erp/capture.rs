use laravel::auth::Authenticated;
use laravel::db::query;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{ChannelCaptureEntryPolicy, User};
use crate::services::channel_capture::inbox::{self, InboxFilters};

#[laravel::query]
pub struct CaptureQuery {
    pub canal: Option<String>,
    pub status: Option<String>,
    pub atribuido: Option<String>,
    pub duplicado: Option<String>,
    pub resposta: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub struct AssignCaptureInput {
    pub assigned_user_id: Option<i64>,
    pub expected_revision: i64,
}

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub struct UpdateCaptureStatusInput {
    #[validate(one_of(["pending", "handled"]).message("Selecione um status válido."))]
    pub status: String,
    pub expected_revision: i64,
}

#[derive(Serialize, laravel::db::FromRow)]
struct FirmMemberOption {
    user_id: i64,
    name: String,
}

pub fn routes(route: &mut Router) {
    route.get("/erp/crm/captura", index);
    route.post("/erp/crm/captura/{id}/atribuir", assign);
    route.post("/erp/crm/captura/{id}/status", update_status);
}

/// Keeps only the query values the inbox understands; unknown channels and statuses are ignored.
fn inbox_filters(raw: &CaptureQuery) -> InboxFilters {
    InboxFilters {
        channel: raw
            .canal
            .as_deref()
            .filter(|v| {
                matches!(
                    *v,
                    "manual" | "website_form" | "website_chatbot" | "whatsapp" | "client_portal"
                )
            })
            .map(str::to_owned),
        status: raw
            .status
            .as_deref()
            .filter(|v| matches!(*v, "pending" | "handled"))
            .map(str::to_owned),
        assigned: raw.atribuido.clone(),
        potential_duplicate_only: raw.duplicado.as_deref() == Some("1"),
        needs_human_reply_only: raw.resposta.as_deref() == Some("1"),
    }
}

/// Active members of the firm, for the assignment picker.
async fn firm_members(firm_id: i64) -> laravel::Result<Vec<FirmMemberOption>> {
    query!(
        "SELECT u.id AS user_id, u.name
         FROM firm_user fu
         JOIN users u ON u.id = fu.user_id
         WHERE fu.firm_id = {firm_id} AND fu.active
         ORDER BY u.name ASC, u.id ASC"
    )
    .select_as::<FirmMemberOption>()
    .await
}

pub async fn index(Authenticated(user): Authenticated<User>, Query(raw): Query<CaptureQuery>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ChannelCaptureEntryPolicy::view_any, ctx.firm.id).await?;
    let can_manage = ChannelCaptureEntryPolicy::manage(&user, ctx.firm.id).await;

    let filters = inbox_filters(&raw);
    let entries = inbox::list_entries(ctx.firm.id, &filters, user.id).await?;
    let members = firm_members(ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Crm/Capture",
        props! {
            firm => ctx.firm,
            entries => entries,
            members => members,
            can_manage => can_manage,
            filters => serde_json::json!({
                "canal": filters.channel,
                "status": filters.status,
                "atribuido": filters.assigned,
                "duplicado": filters.potential_duplicate_only,
                "resposta": filters.needs_human_reply_only,
            }),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn assign(
    Authenticated(user): Authenticated<User>,
    Params(entry_id): Params<i64>,
    Valid(input): Valid<AssignCaptureInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ChannelCaptureEntryPolicy::manage, ctx.firm.id).await?;

    inbox::assign_entry(
        ctx.firm.id,
        entry_id,
        user.id,
        input.assigned_user_id,
        input.expected_revision,
    )
    .await?;

    Ok(Redirect::to("/erp/crm/captura"))
}

pub async fn update_status(
    Authenticated(user): Authenticated<User>,
    Params(entry_id): Params<i64>,
    Valid(input): Valid<UpdateCaptureStatusInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ChannelCaptureEntryPolicy::manage, ctx.firm.id).await?;

    inbox::update_status(ctx.firm.id, entry_id, user.id, &input.status, input.expected_revision).await?;

    Ok(Redirect::to("/erp/crm/captura"))
}
