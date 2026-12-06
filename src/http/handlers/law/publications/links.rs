//! Linking a publication to a case by hand.

use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use super::{find_visible_case, find_visible_publication, show_path};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::publication::{MATCH_MANUAL, STATUS_MATCHED, STATUS_UNMATCHED};
use crate::models::{PublicationPolicy, User, record_activity};
use crate::services::publications::import::SUBJECT_TYPE;

#[laravel::input]
#[validate(authenticated)]
pub struct LinkInput {
    #[validate(required.message("Selecione o processo."))]
    pub legal_case_id: i64,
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
    let status = if publication.status == STATUS_UNMATCHED {
        STATUS_MATCHED.to_string()
    } else {
        publication.status.clone()
    };
    update!(publication {
        legal_case_id: Some(legal_case.id),
        match_reason: Some(MATCH_MANUAL.to_string()),
        matched_by_user_id: Some(user.id),
        status: status,
    })
    .await?;
    // Linking to (or away from) a sealed case encrypts (or decrypts) the publication (#28).
    publication.sync_sealing().await?;
    if publication.sealed_content.is_none() && publication.status != "discarded" {
        let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
            firm_id: ctx.firm.id,
            source_type: crate::models::rag_chunk::SOURCE_PUBLICATION.to_string(),
            source_id: publication.id,
        })
        .await;
    }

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
