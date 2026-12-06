use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::civil;
use serde::Serialize;
use serde_json::json;

use crate::http::handlers::law::secure_upload;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{LgpdGovernanceRecord, LgpdGovernanceRecordPolicy, User, VaultDocument, record_activity};
use crate::services::crm_funnel::field_error;
use crate::services::vault::{self, MAX_DOCUMENT_BYTES, NewDocument};
use crate::support::civil_periods::add_years_cc132;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateGovernanceInput {
    #[validate(required)]
    pub expected_revision: i64,
    #[validate(max_length(255))]
    pub dpo_name: Option<String>,
    #[validate(email.message("Informe um e-mail válido."), max_length(255))]
    pub dpo_email: Option<String>,
    #[validate(max_length(50))]
    pub dpo_phone: Option<String>,
    pub ripd_vault_document_id: Option<i64>,
    #[validate(max_length(64))]
    pub ripd_version: Option<String>,
    #[validate(date)]
    pub ripd_date: Option<civil::Date>,
    #[validate(date)]
    pub last_reviewed_on: Option<civil::Date>,
    #[validate(max_length(4000))]
    pub notes: Option<String>,
}

#[derive(Serialize)]
struct GovernanceView {
    dpo_name: Option<String>,
    dpo_email: Option<String>,
    dpo_phone: Option<String>,
    ripd_vault_document_id: Option<i64>,
    ripd_document_title: Option<String>,
    ripd_version: Option<String>,
    ripd_date: Option<civil::Date>,
    last_reviewed_on: Option<civil::Date>,
    needs_review: bool,
    notes: Option<String>,
    revision: i64,
}

#[derive(Serialize)]
struct VaultDocOption {
    id: i64,
    title: String,
    created_at: laravel::time::Timestamp,
}

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LgpdGovernanceRecordPolicy::view, ctx.firm.id).await?;

    let record = ensure_record(ctx.firm.id).await?;
    let today = crate::services::retention::today()?;
    let needs_review = record.last_reviewed_on.is_none_or(|d| add_years_cc132(d, 1) < today);

    let ripd_document_title = match record.ripd_vault_document_id {
        Some(doc_id) => VaultDocument::query()
            .filter(
                VaultDocument::firm_id.eq(ctx.firm.id)
                    & VaultDocument::id.eq(doc_id)
                    & VaultDocument::deleted_at.is_null(),
            )
            .first()
            .await?
            .and_then(|d| vault::title(&d).ok()),
        None => None,
    };

    let vault_docs = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(ctx.firm.id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null(),
        )
        .order_by(VaultDocument::id.desc())
        .limit(50)
        .get()
        .await?
        .into_iter()
        .filter_map(|d| {
            vault::title(&d).ok().map(|title| VaultDocOption {
                id: d.id,
                title,
                created_at: d.created_at,
            })
        })
        .collect::<Vec<_>>();

    let view = GovernanceView {
        dpo_name: record.dpo_name,
        dpo_email: record.dpo_email,
        dpo_phone: record.dpo_phone,
        ripd_vault_document_id: record.ripd_vault_document_id,
        ripd_document_title,
        ripd_version: record.ripd_version,
        ripd_date: record.ripd_date,
        last_reviewed_on: record.last_reviewed_on,
        needs_review,
        notes: record.notes_encrypted.map(|n| n.as_str().to_string()),
        revision: record.revision,
    };

    Ok(inertia::render(
        "Erp/Adm/LgpdGovernance",
        props! {
            firm => ctx.firm,
            governance => view,
            vault_docs => vault_docs,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn update_record(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<UpdateGovernanceInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LgpdGovernanceRecordPolicy::manage, ctx.firm.id).await?;
    let _ = ensure_record(ctx.firm.id).await?;

    if let Some(doc_id) = input.ripd_vault_document_id {
        let exists = VaultDocument::query()
            .filter(
                VaultDocument::firm_id.eq(ctx.firm.id)
                    & VaultDocument::id.eq(doc_id)
                    & VaultDocument::deleted_at.is_null(),
            )
            .exists()
            .await?;
        if !exists {
            return Err(laravel::abort(404));
        }
    }

    let now = laravel::now().timestamp();
    let dpo_name = clean_opt(input.dpo_name.as_deref());
    let dpo_email = clean_opt(input.dpo_email.as_deref());
    let dpo_phone = clean_opt(input.dpo_phone.as_deref());
    let ripd_version = clean_opt(input.ripd_version.as_deref());
    let notes = clean_opt(input.notes.as_deref());

    db::transaction(async |_| {
        let Some(mut locked) = LgpdGovernanceRecord::query()
            .filter(LgpdGovernanceRecord::firm_id.eq(ctx.firm.id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort(404));
        };
        if locked.revision != input.expected_revision {
            return Err(laravel::abort_with(
                409,
                "Os registros de governança foram atualizados por outro usuário. Recarregue a página.",
            ));
        }

        let next_rev = locked.revision + 1;
        let reviewed_by = if input.last_reviewed_on.is_some() {
            Some(user.id)
        } else {
            locked.reviewed_by_user_id
        };
        update!(locked {
            dpo_name: dpo_name,
            dpo_email: dpo_email,
            dpo_phone: dpo_phone,
            ripd_vault_document_id: input.ripd_vault_document_id,
            ripd_version: ripd_version,
            ripd_date: input.ripd_date,
            last_reviewed_on: input.last_reviewed_on,
            reviewed_by_user_id: reviewed_by,
            notes_encrypted: notes,
            revision: next_rev,
            updated_at: now,
        })
        .await?;

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "lgpd_governance.updated",
            Some("LgpdGovernanceRecord"),
            Some(locked.id),
            json!({
                "has_dpo": locked.dpo_email.is_some(),
                "has_ripd": locked.ripd_vault_document_id.is_some(),
                "last_reviewed_on": locked.last_reviewed_on.map(|d| d.to_string()),
            }),
        )
        .await?;

        Ok(())
    })
    .await?;

    Ok(Redirect::to("/adm/lgpd/governanca").with("status", "Registros de governança LGPD atualizados."))
}

pub async fn upload_ripd(
    Authenticated(user): Authenticated<User>,
    request: secure_upload::SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LgpdGovernanceRecordPolicy::manage, ctx.firm.id).await?;

    let input = secure_upload::parse(request, "file", MAX_DOCUMENT_BYTES).await?;
    let title = input
        .fields
        .get("title")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "RIPD - Relatório de Impacto à Proteção de Dados".to_string());
    let ripd_version = clean_opt(input.fields.get("ripd_version").map(String::as_str));
    let ripd_date = input
        .fields
        .get("ripd_date")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<civil::Date>()
                .map_err(|_| field_error("ripd_date", "Informe uma data válida para o RIPD."))
        })
        .transpose()?;

    let doc = vault::store_bytes(
        ctx.firm.id,
        NewDocument {
            title: &title,
            kind: "contract",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(user.id),
            retention_obligation: true,
            source_filing_proof_id: None,
            record_upload: true,
        },
        input.bytes,
    )
    .await?;

    let _ = ensure_record(ctx.firm.id).await?;
    let now = laravel::now().timestamp();
    let today = crate::services::retention::today()?;

    db::transaction(async |_| {
        let Some(mut locked) = LgpdGovernanceRecord::query()
            .filter(LgpdGovernanceRecord::firm_id.eq(ctx.firm.id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort(404));
        };
        let next_rev = locked.revision + 1;
        let next_version = ripd_version.or_else(|| locked.ripd_version.clone());
        let next_date = ripd_date.or(Some(today));
        update!(locked {
            ripd_vault_document_id: Some(doc.id),
            ripd_version: next_version,
            ripd_date: next_date,
            last_reviewed_on: Some(today),
            reviewed_by_user_id: Some(user.id),
            revision: next_rev,
            updated_at: now,
        })
        .await?;

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "lgpd_governance.ripd_uploaded",
            Some("LgpdGovernanceRecord"),
            Some(locked.id),
            json!({ "vault_document_id": doc.id }),
        )
        .await?;
        Ok(())
    })
    .await?;

    Ok(Redirect::to("/adm/lgpd/governanca").with("status", "RIPD salvo com criptografia no Cofre."))
}

async fn ensure_record(firm_id: i64) -> laravel::Result<LgpdGovernanceRecord> {
    if let Some(existing) = LgpdGovernanceRecord::query()
        .filter(LgpdGovernanceRecord::firm_id.eq(firm_id))
        .first()
        .await?
    {
        return Ok(existing);
    }
    let now = laravel::now().timestamp();
    create!(LgpdGovernanceRecord {
        firm_id,
        revision: 1,
        created_at: now,
        updated_at: now,
    })
    .await
}

fn clean_opt(val: Option<&str>) -> Option<String> {
    val.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}
