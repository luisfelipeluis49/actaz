//! Party-name and custom-term DJEN monitoring (Jurídico > Publicações > Monitoramento por nomes, #217).

mod view;

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db;
use laravel::inertia::{self, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use crate::config::services::Djen;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::publication_watchlist::{KIND_CONTACT, KIND_CUSTOM_TERM, MIN_TERM_CHARS, STATUS_LINKED};
use crate::models::{
    Contact, PublicationWatchlist, PublicationWatchlistHit, PublicationWatchlistPolicy, User, record_activity,
};
use crate::services::publications::watchlist::review;

pub const BASE_PATH: &str = "/erp/juridico/publicacoes/monitoramento-nomes";
const MIN_TERM_MSG: &str = "O termo monitorado deve ter pelo menos 5 caracteres (mínimo exigido pelo DJEN).";
const PURPOSE_REQUIRED_MSG: &str =
    "Informe a finalidade jurídica (mínimo 5 caracteres) para monitorar um termo personalizado (LGPD).";
const CONTACT_TERM_OVERRIDE_MSG: &str = "Para monitorar um termo diferente do nome do contato, use o tipo termo personalizado com finalidade jurídica (LGPD).";
const DUPLICATE_CONTACT_MSG: &str = "Este contato já está sendo monitorado.";
const DUPLICATE_TERM_MSG: &str = "Este termo personalizado já está cadastrado.";
const LINKED_HITS_DELETE_MSG: &str =
    "Este monitoramento possui resultados vinculados. Pause o monitoramento em vez de excluí-lo.";

#[laravel::query]
#[derive(Serialize)]
pub struct WatchlistFilters {
    #[default = "pending_review".to_string()]
    #[validate(one_of(["pending_review", "linked", "dismissed", "all"]))]
    pub status: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreWatchlistInput {
    #[validate(required, one_of(["contact", "custom_term"]))]
    pub kind: String,
    pub contact_id: Option<i64>,
    #[validate(max_length(200))]
    pub term: Option<String>,
    #[validate(max_length(500))]
    pub purpose_note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct LinkHitInput {
    pub homonym_confirmed: bool,
    pub contact_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    #[validate(min_value(1))]
    pub revision: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DismissHitInput {
    #[validate(min_value(1))]
    pub revision: i64,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<WatchlistFilters>,
    config: Section<Djen>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PublicationWatchlistPolicy::view_any, ctx.firm.id)
        .await?;
    let can_manage = PublicationWatchlistPolicy::manage_any(&user, ctx.firm.id).await;
    let data = view::load_page_data(user.id, ctx.firm.id, &filters.status, can_manage).await?;

    Ok(inertia::render(
        "Erp/Law/Publications/Watchlist",
        props! {
            firm => ctx.firm,
            watchlists => data.watchlists,
            contacts => data.contacts,
            hits => data.hits,
            cases => data.cases,
            filters => filters,
            counts => data.counts,
            watchlist_enabled => config.watchlist_enabled,
            can_manage => can_manage,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .into_response()
    .with_header("cache-control", "private, no-store"))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<StoreWatchlistInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PublicationWatchlistPolicy::manage_any, ctx.firm.id)
        .await?;

    let (contact_id, term, purpose_note) = match input.kind.as_str() {
        KIND_CONTACT => prepare_contact_watchlist(ctx.firm.id, &input).await?,
        KIND_CUSTOM_TERM => prepare_custom_term_watchlist(ctx.firm.id, &input).await?,
        _ => return Err(field_error("kind", "Tipo de monitoramento inválido.")),
    };

    let created = create!(PublicationWatchlist {
        firm_id: ctx.firm.id,
        kind: input.kind.clone(),
        contact_id,
        term,
        purpose_note,
        active: true,
        created_by_user_id: Some(user.id),
    })
    .await
    .map_err(|err| map_store_error(err, &input.kind))?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "publication_watchlist.created",
        Some("publication_watchlist"),
        Some(created.id),
        json!({ "kind": created.kind, "contact_id": created.contact_id }),
    )
    .await?;

    Ok(Redirect::to(BASE_PATH).with("status", "Monitoramento adicionado."))
}

pub async fn toggle(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PublicationWatchlistPolicy::manage_any, ctx.firm.id)
        .await?;
    let mut watchlist = find_firm_watchlist(ctx.firm.id, id).await?;
    user.authorize(PublicationWatchlistPolicy::manage, &watchlist).await?;

    let next_active = !watchlist.active;
    update!(watchlist { active: next_active }).await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "publication_watchlist.toggled",
        Some("publication_watchlist"),
        Some(watchlist.id),
        json!({ "active": next_active }),
    )
    .await?;

    let msg = if next_active {
        "Monitoramento reativado."
    } else {
        "Monitoramento pausado."
    };
    Ok(Redirect::to(BASE_PATH).with("status", msg))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PublicationWatchlistPolicy::manage_any, ctx.firm.id)
        .await?;
    let watchlist = find_firm_watchlist(ctx.firm.id, id).await?;
    user.authorize(PublicationWatchlistPolicy::manage, &watchlist).await?;

    let has_linked_hits = PublicationWatchlistHit::query()
        .filter(
            PublicationWatchlistHit::firm_id.eq(ctx.firm.id)
                & PublicationWatchlistHit::watchlist_id.eq(watchlist.id)
                & PublicationWatchlistHit::status.eq(STATUS_LINKED),
        )
        .exists()
        .await?;
    if has_linked_hits {
        return Err(laravel::abort_with(422, LINKED_HITS_DELETE_MSG));
    }

    let watchlist_id = watchlist.id;
    watchlist.delete().await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "publication_watchlist.deleted",
        Some("publication_watchlist"),
        Some(watchlist_id),
        json!({}),
    )
    .await?;

    Ok(Redirect::to(BASE_PATH).with("status", "Monitoramento removido."))
}

pub async fn link_hit(
    Authenticated(user): Authenticated<User>,
    Params(hit_id): Params<i64>,
    Valid(input): Valid<LinkHitInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PublicationWatchlistPolicy::manage_any, ctx.firm.id)
        .await?;

    review::link_hit(
        ctx.firm.id,
        hit_id,
        &user,
        input.contact_id,
        input.legal_case_id,
        input.homonym_confirmed,
        input.revision,
    )
    .await?;

    Ok(Redirect::to(BASE_PATH).with("status", "Resultado vinculado com sucesso."))
}

pub async fn dismiss_hit(
    Authenticated(user): Authenticated<User>,
    Params(hit_id): Params<i64>,
    Valid(input): Valid<DismissHitInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PublicationWatchlistPolicy::manage_any, ctx.firm.id)
        .await?;

    review::dismiss_hit(ctx.firm.id, hit_id, &user, input.revision).await?;

    Ok(Redirect::to(BASE_PATH).with("status", "Resultado descartado."))
}

async fn prepare_contact_watchlist(
    firm_id: i64,
    input: &StoreWatchlistInput,
) -> laravel::Result<(Option<i64>, String, Option<String>)> {
    let Some(cid) = input.contact_id else {
        return Err(field_error("contact_id", "Selecione um contato do escritório."));
    };
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(cid) & Contact::anonymized_at.is_null())
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let contact_term = contact.name.trim();
    if let Some(provided) = input.term.as_deref().map(str::trim).filter(|s| !s.is_empty())
        && provided != contact_term
    {
        return Err(field_error("term", CONTACT_TERM_OVERRIDE_MSG));
    }
    let term = contact_term.to_string();
    if term.chars().count() < MIN_TERM_CHARS {
        return Err(field_error("term", MIN_TERM_MSG));
    }

    let duplicate = PublicationWatchlist::query()
        .filter(PublicationWatchlist::firm_id.eq(firm_id) & PublicationWatchlist::contact_id.eq(cid))
        .exists()
        .await?;
    if duplicate {
        return Err(field_error("contact_id", DUPLICATE_CONTACT_MSG));
    }

    Ok((Some(cid), term, clean_optional(input.purpose_note.as_deref())))
}

async fn prepare_custom_term_watchlist(
    firm_id: i64,
    input: &StoreWatchlistInput,
) -> laravel::Result<(Option<i64>, String, Option<String>)> {
    let term = input.term.as_deref().map(str::trim).unwrap_or_default().to_string();
    if term.chars().count() < MIN_TERM_CHARS {
        return Err(field_error("term", MIN_TERM_MSG));
    }
    let note = input
        .purpose_note
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    if note.chars().count() < MIN_TERM_CHARS {
        return Err(field_error("purpose_note", PURPOSE_REQUIRED_MSG));
    }

    let lowered = term.to_lowercase();
    let duplicate = db::query!(
        "SELECT EXISTS(
             SELECT 1 FROM publication_watchlists
             WHERE firm_id = {firm_id} AND kind = 'custom_term' AND lower(term) = {lowered}
         )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if duplicate {
        return Err(field_error("term", DUPLICATE_TERM_MSG));
    }

    Ok((None, term, Some(note)))
}

fn map_store_error(error: laravel::Error, kind: &str) -> laravel::Error {
    if !is_unique_violation(&error) {
        return error;
    }
    if kind == KIND_CONTACT {
        field_error("contact_id", DUPLICATE_CONTACT_MSG)
    } else {
        field_error("term", DUPLICATE_TERM_MSG)
    }
}

fn is_unique_violation(error: &laravel::Error) -> bool {
    error
        .downcast_ref::<db::DatabaseError>()
        .and_then(db::DatabaseError::as_server_error)
        .and_then(|server| server.code.as_deref())
        .is_some_and(|code| code == "23505")
}

fn clean_optional(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|s| !s.is_empty()).map(ToString::to_string)
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

async fn find_firm_watchlist(firm_id: i64, id: i64) -> laravel::Result<PublicationWatchlist> {
    PublicationWatchlist::query()
        .filter(PublicationWatchlist::firm_id.eq(firm_id) & PublicationWatchlist::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}
