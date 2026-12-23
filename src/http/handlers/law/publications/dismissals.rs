//! Dismissing a publication (and undoing it).

use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use super::find_visible_publication;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::publication::{STATUS_DISMISSED, STATUS_MATCHED, STATUS_UNMATCHED};
use crate::models::{PublicationPolicy, User, record_activity};
use crate::services::publications::import::SUBJECT_TYPE;
use crate::services::publications::inbox::show_path;

#[laravel::input]
#[validate(authenticated)]
pub struct DismissalInput {
    #[validate(
        required.message("Informe o motivo do descarte."),
        max_length(1000).message("Use no máximo :max caracteres.")
    )]
    pub reason: String,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<DismissalInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut publication = find_visible_publication(&user, ctx.firm.id, id).await?;
    user.authorize(PublicationPolicy::manage, &publication).await?;

    if !publication.is_pending() {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Só é possível descartar publicações pendentes de triagem.");
        return Err(errors.into());
    }

    update!(publication {
        status: STATUS_DISMISSED,
        dismissed_reason: Some(input.reason.trim().to_string()),
    })
    .await?;
    crate::services::rag::purge_source(
        ctx.firm.id,
        crate::models::rag_chunk::SOURCE_PUBLICATION,
        publication.id,
    )
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "publication.dismissed",
        Some(SUBJECT_TYPE),
        Some(publication.id),
        json!({ "legal_case_id": publication.legal_case_id }),
    )
    .await?;

    Ok(Redirect::to(show_path(publication.id)).with("status", "Publicação descartada."))
}

/// Restores a dismissed publication to the inbox.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut publication = find_visible_publication(&user, ctx.firm.id, id).await?;
    user.authorize(PublicationPolicy::manage, &publication).await?;

    if publication.status == STATUS_DISMISSED {
        let status = if publication.legal_case_id.is_some() {
            STATUS_MATCHED
        } else {
            STATUS_UNMATCHED
        };
        update!(publication {
            status: status,
            dismissed_reason: None::<String>,
        })
        .await?;

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "publication.restored",
            Some(SUBJECT_TYPE),
            Some(publication.id),
            json!({ "status": status }),
        )
        .await?;
    }

    Ok(Redirect::to(show_path(publication.id)).with("status", "Publicação devolvida à caixa de entrada."))
}
