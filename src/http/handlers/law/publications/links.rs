//! Linking a publication to a case by hand.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use super::{find_visible_case, find_visible_publication};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::publication::{MATCH_MANUAL, STATUS_MATCHED, STATUS_UNMATCHED};
use crate::models::{LegalCase, Publication, PublicationPolicy, User, record_activity};
use crate::services::case_act_explanations::withdraw_moved_publication;
use crate::services::publications::import::SUBJECT_TYPE;
use crate::services::publications::inbox::show_path;

#[laravel::input]
#[validate(authenticated)]
pub struct LinkInput {
    #[validate(required.message("Selecione o processo."))]
    pub legal_case_id: i64,
}

/// Runs in one transaction: a client never reads what was written for the client of the former case.
async fn link_case(publication: &mut Publication, legal_case: &LegalCase, user_id: i64) -> laravel::Result<()> {
    let status = if publication.status == STATUS_UNMATCHED {
        STATUS_MATCHED.to_string()
    } else {
        publication.status.clone()
    };
    withdraw_moved_publication(publication.firm_id, publication.id, legal_case.id).await?;
    update!(publication {
        legal_case_id: Some(legal_case.id),
        match_reason: Some(MATCH_MANUAL.to_string()),
        matched_by_user_id: Some(user_id),
        status: status,
    })
    .await?;
    // Linking to (or away from) a sealed case encrypts (or decrypts) the publication (#28).
    publication.sync_sealing().await
}

async fn reindex_if_readable(publication: &Publication, firm_id: i64) {
    if publication.sealed_content.is_some() || publication.status == "discarded" {
        return;
    }
    let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
        firm_id,
        source_type: crate::models::rag_chunk::SOURCE_PUBLICATION.to_string(),
        source_id: publication.id,
    })
    .await;
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<LinkInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut publication = find_visible_publication(&user, ctx.firm.id, id).await?;
    user.authorize(PublicationPolicy::manage, &publication).await?;

    let Some(legal_case) = find_visible_case(user.id, ctx.firm.id, input.legal_case_id).await? else {
        let mut errors = InvalidInput::new();
        errors.add("legal_case_id", "Selecione um processo do escritório.");
        return Err(errors.into());
    };

    let previous_case_id = publication.legal_case_id;
    db::transaction(async |_| link_case(&mut publication, &legal_case, user.id).await).await?;
    reindex_if_readable(&publication, ctx.firm.id).await;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "publication.linked",
        Some(SUBJECT_TYPE),
        Some(publication.id),
        json!({ "legal_case_id": legal_case.id, "previous_legal_case_id": previous_case_id }),
    )
    .await?;

    Ok(Redirect::to(show_path(publication.id)).with("status", "Publicação vinculada ao processo."))
}
