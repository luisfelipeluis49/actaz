use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Redirect;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::queue;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::jobs::IndexRagSource;
use crate::models::firm_memory::{SCOPE_FIRM, SCOPE_PERSONAL, STATUS_APPROVED, STATUS_PROPOSED, STATUS_REJECTED};
use crate::models::rag_chunk::SOURCE_FIRM_MEMORY;
use crate::models::{FirmMemory, FirmMemoryPolicy, LegalCase, LegalCasePolicy, User};
use crate::services::crm_funnel::field_error;
use crate::services::rag;
use crate::support::lenient_encrypted::{LenientEncrypted, NotThePlaceholder, shown};

const PATH: &str = "/erp/juridico/memoria";
const MEMORIES: &str = "firm_memories";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.post(PATH, store);
    route.put("/erp/juridico/memoria/{id}", edit_entry);
    route.delete("/erp/juridico/memoria/{id}", destroy);
    route.post("/erp/juridico/memoria/{id}/aprovacao", approve);
    route.post("/erp/juridico/memoria/{id}/rejeicao", reject);
}

#[derive(Serialize)]
struct MemoryRow {
    id: i64,
    title: String,
    content: String,
    /// Fields that the form shows empty, as no key opens what is stored.
    title_unreadable: bool,
    content_unreadable: bool,
    scope: String,
    status: String,
    proposed_by_agent: Option<String>,
    created_at: laravel::time::Timestamp,
    can_manage: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct MemoryInput {
    #[validate(required, max_length(160), NotThePlaceholder)]
    pub title: String,
    #[validate(required, max_length(4000), NotThePlaceholder)]
    pub content: String,
    #[validate(required)]
    pub scope: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct MemoryEditInput {
    #[validate(max_length(160), NotThePlaceholder)]
    pub title: Option<String>,
    #[validate(max_length(4000), NotThePlaceholder)]
    pub content: Option<String>,
    #[validate(required)]
    pub scope: String,
}

/// What one field of the entry holds after the save. Only a text that no key opens may be left empty: it stays (#519).
async fn edited(
    stored: &LenientEncrypted<String>,
    field: &str,
    typed: Option<String>,
) -> laravel::Result<LenientEncrypted<String>> {
    let typed = typed.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty());
    if typed.is_none() && !stored.is_unreadable() {
        return Err(field_error(field, "Preencha este campo."));
    }
    stored.after_form(typed).await
}

/// The approved memories and the pending proposals the viewer may read, newest first.
async fn memory_rows(user: &User, firm_id: i64, can_manage: bool) -> laravel::Result<(Vec<MemoryRow>, Vec<MemoryRow>)> {
    let rows = FirmMemory::query()
        .filter(
            FirmMemory::firm_id.eq(firm_id)
                & (FirmMemory::status.eq(STATUS_APPROVED) | FirmMemory::status.eq(STATUS_PROPOSED))
                & (FirmMemory::scope.eq(SCOPE_FIRM) | FirmMemory::user_id.eq(Some(user.id))),
        )
        .order_by(FirmMemory::id.desc())
        .limit(200)
        .get()
        .await?;

    let mut memories = Vec::new();
    let mut proposals = Vec::new();
    for item in rows {
        if let Some(case_id) = item.legal_case_id
            && !is_case_accessible(user, firm_id, case_id).await
        {
            continue;
        }
        let proposed = item.status == STATUS_PROPOSED;
        let row = memory_row(item, can_manage);
        if proposed {
            proposals.push(row);
        } else {
            memories.push(row);
        }
    }
    Ok((memories, proposals))
}

fn memory_row(item: FirmMemory, can_manage: bool) -> MemoryRow {
    MemoryRow {
        id: item.id,
        title: shown(&item.title_encrypted, MEMORIES, item.id),
        content: shown(&item.content_encrypted, MEMORIES, item.id),
        title_unreadable: item.title_encrypted.is_unreadable(),
        content_unreadable: item.content_encrypted.is_unreadable(),
        scope: item.scope,
        status: item.status,
        proposed_by_agent: item.proposed_by_agent,
        created_at: item.created_at,
        can_manage,
    }
}

async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmMemoryPolicy::view_any, &ctx.firm.id).await?;

    let can_manage = FirmMemoryPolicy::create(&user, &ctx.firm.id).await;
    let (memories, proposals) = memory_rows(&user, ctx.firm.id, can_manage).await?;

    Ok(inertia::render(
        "Erp/Law/Memory",
        props! {
            firm => ctx.firm,
            memories,
            proposals,
            can_manage,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_headers([("cache-control", "private, no-store"), ("pragma", "no-cache")]))
}

async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<MemoryInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FirmMemoryPolicy::create, &ctx.firm.id).await?;
    validate_scope(&input.scope)?;

    let now = laravel::now().timestamp();
    let memory = create!(FirmMemory {
        firm_id: ctx.firm.id,
        user_id: Some(user.id),
        legal_case_id: None::<i64>,
        scope: input.scope,
        status: STATUS_APPROVED.to_string(),
        title_encrypted: input.title.trim().to_string(),
        content_encrypted: input.content.trim().to_string(),
        proposed_by_agent: None::<String>,
        approved_by_id: Some(user.id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await?;

    let _ = queue::dispatch(IndexRagSource {
        firm_id: ctx.firm.id,
        source_type: SOURCE_FIRM_MEMORY.to_string(),
        source_id: memory.id,
    })
    .await;

    Ok(redirect!(index).with("status", "Entrada adicionada à memória do escritório."))
}

async fn edit_entry(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<MemoryEditInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut memory = find_visible_memory(ctx.firm.id, id, &user).await?;
    user.authorize(FirmMemoryPolicy::update, &memory).await?;
    validate_scope(&input.scope)?;

    let now = laravel::now().timestamp();
    let user_id = if input.scope == SCOPE_PERSONAL {
        Some(user.id)
    } else {
        memory.user_id
    };
    let title = edited(&memory.title_encrypted, "title", input.title).await?;
    let content = edited(&memory.content_encrypted, "content", input.content).await?;
    update!(memory {
        user_id: user_id,
        title_encrypted: title,
        scope: input.scope,
        content_encrypted: content,
        updated_at: now,
    })
    .await?;

    if memory.status == STATUS_APPROVED {
        let _ = queue::dispatch(IndexRagSource {
            firm_id: ctx.firm.id,
            source_type: SOURCE_FIRM_MEMORY.to_string(),
            source_id: memory.id,
        })
        .await;
    }

    Ok(redirect!(index).with("status", "Entrada atualizada."))
}

async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let memory = find_visible_memory(ctx.firm.id, id, &user).await?;
    user.authorize(FirmMemoryPolicy::delete, &memory).await?;

    let memory_id = memory.id;
    Box::pin(db::transaction(async |tx| {
        rag::purge_source_in(tx, ctx.firm.id, SOURCE_FIRM_MEMORY, memory_id).await?;
        Box::pin(crate::services::agent_runtime::scrub_runs_for_source_in(
            tx,
            ctx.firm.id,
            SOURCE_FIRM_MEMORY,
            memory_id,
            "[eliminado]",
        ))
        .await?;
        tx.query("DELETE FROM firm_memories WHERE firm_id = $1 AND id = $2")
            .bind(ctx.firm.id)
            .bind(memory_id)
            .delete()
            .await?;
        Ok(())
    }))
    .await?;

    Ok(redirect!(index).with("status", "Entrada removida da memória do escritório."))
}

async fn approve(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut memory = find_visible_memory(ctx.firm.id, id, &user).await?;
    user.authorize(FirmMemoryPolicy::approve, &memory).await?;
    if memory.status != STATUS_PROPOSED {
        return Err(laravel::abort(409));
    }

    let now = laravel::now().timestamp();
    update!(memory {
        status: STATUS_APPROVED.to_string(),
        approved_by_id: Some(user.id),
        approved_at: Some(now),
        updated_at: now,
    })
    .await?;

    let _ = queue::dispatch(IndexRagSource {
        firm_id: ctx.firm.id,
        source_type: SOURCE_FIRM_MEMORY.to_string(),
        source_id: memory.id,
    })
    .await;

    Ok(redirect!(index).with("status", "Proposta aprovada e adicionada à memória."))
}

async fn reject(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let memory = find_visible_memory(ctx.firm.id, id, &user).await?;
    user.authorize(FirmMemoryPolicy::approve, &memory).await?;
    if memory.status != STATUS_PROPOSED {
        return Err(laravel::abort(409));
    }

    let now = laravel::now().timestamp();
    let memory_id = memory.id;
    let firm_id = ctx.firm.id;
    Box::pin(db::transaction(async |tx| {
        rag::purge_source_in(tx, firm_id, SOURCE_FIRM_MEMORY, memory_id).await?;
        tx.query("UPDATE firm_memories SET status = $1, updated_at = $2 WHERE firm_id = $3 AND id = $4")
            .bind(STATUS_REJECTED)
            .bind(now)
            .bind(firm_id)
            .bind(memory_id)
            .update()
            .await?;
        Ok(())
    }))
    .await?;

    Ok(redirect!(index).with("status", "Proposta rejeitada."))
}

async fn find_visible_memory(firm_id: i64, id: i64, user: &User) -> laravel::Result<FirmMemory> {
    let memory = FirmMemory::query()
        .filter(FirmMemory::firm_id.eq(firm_id) & FirmMemory::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !memory.is_visible_to(user.id) {
        return Err(laravel::abort(404));
    }
    if let Some(case_id) = memory.legal_case_id
        && !is_case_accessible(user, firm_id, case_id).await
    {
        return Err(laravel::abort(404));
    }
    Ok(memory)
}

async fn is_case_accessible(user: &User, firm_id: i64, case_id: i64) -> bool {
    let Ok(case) = LegalCase::find_visible(user.id, firm_id, case_id).await else {
        return false;
    };
    !case.is_sealed && LegalCasePolicy::view(user, &case).await
}

fn validate_scope(scope: &str) -> laravel::Result<()> {
    if !matches!(scope, SCOPE_FIRM | SCOPE_PERSONAL) {
        return Err(field_error(
            "scope",
            "Selecione um escopo válido (escritório ou pessoal).",
        ));
    }
    Ok(())
}
