use laravel::auth::Authenticated;
use laravel::prelude::*;

use super::{PATH, find_document, visible_case_for_document};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{User, VaultDocumentPolicy};
use crate::services::crm_funnel::field_error;
use crate::services::ged::{self, TransitionInput};

#[laravel::input]
#[validate(authenticated)]
pub struct LifecycleTransitionInput {
    #[validate(required, max_length(24))]
    pub to_state: String,
    pub expected_revision: i64,
    #[validate(max_length(500))]
    pub reason: Option<String>,
    pub outside_platform_signed: Option<bool>,
}

pub(super) async fn transition_lifecycle(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<LifecycleTransitionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::manage_lifecycle, &ctx.firm.id)
        .await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let updated = Box::pin(ged::transition_document(
        ctx.firm.id,
        document.id,
        user.id,
        TransitionInput {
            to_state: &input.to_state,
            expected_revision: input.expected_revision,
            reason: input.reason.as_deref(),
            outside_platform_signed: input.outside_platform_signed.unwrap_or(false),
            via_signing_flow: false,
        },
    ))
    .await?;
    Ok(Redirect::to(PATH).with("status", format!("Estado atualizado para {}.", updated.lifecycle_state)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct ReopenDocumentInput {
    pub expected_revision: i64,
    #[validate(required, max_length(500))]
    pub reason: String,
    #[validate(max_length(500))]
    pub signed_justification: Option<String>,
}

pub(super) async fn reabrir(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ReopenDocumentInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::manage_lifecycle, &ctx.firm.id)
        .await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    Box::pin(ged::reabrir_document(
        ctx.firm.id,
        document.id,
        user.id,
        input.expected_revision,
        &input.reason,
        input.signed_justification.as_deref(),
    ))
    .await?;
    Ok(Redirect::to(PATH).with("status", "Documento reaberto para rascunho."))
}

pub(super) async fn verify_integrity(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::view, &ctx.firm.id).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let ok = ged::verify_integrity(ctx.firm.id, &document, user.id).await?;
    if !ok {
        return Err(field_error(
            "integrity",
            "Falha na verificação de integridade: o arquivo armazenado foi adulterado ou está corrompido.",
        ));
    }
    Ok(Redirect::to(PATH).with("status", "Integridade verificada: hash SHA-256 íntegro."))
}

#[laravel::input]
#[validate(authenticated)]
pub struct LegalHoldInput {
    pub hold: bool,
    pub expected_revision: i64,
    #[validate(max_length(500))]
    pub reason: Option<String>,
}

pub(super) async fn toggle_legal_hold(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<LegalHoldInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(VaultDocumentPolicy::manage_lifecycle, &ctx.firm.id)
        .await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    ged::set_legal_hold(
        ctx.firm.id,
        document.id,
        user.id,
        input.expected_revision,
        input.hold,
        input.reason.as_deref(),
    )
    .await?;
    Ok(Redirect::to(PATH).with(
        "status",
        if input.hold {
            "Bloqueio legal (legal hold) ativado para o documento."
        } else {
            "Bloqueio legal (legal hold) removido do documento."
        },
    ))
}
