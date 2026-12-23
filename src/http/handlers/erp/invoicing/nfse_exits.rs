//! Ways out of an unfinished NFS-e attempt: discard, administrator's closing, and the typed issue date
//! (#459, ADR 0086).

use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, User};
use crate::services::nfse::{self, AttemptRef, ClosedAttempt};

use super::PATH;

#[laravel::input]
#[validate(authenticated)]
pub(super) struct DiscardAttemptInput {
    pub document_id: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct CloseAttemptInput {
    pub document_id: i64,
    #[validate(required.message("Informe uma justificativa entre 15 e 255 caracteres."))]
    pub reason_text: String,
    pub confirm_no_note: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct IssueDateInput {
    pub document_id: i64,
    #[validate(required.message("Informe uma data válida."))]
    pub issued_on: String,
}

pub(super) fn routes(route: &mut Router) {
    route.post("/erp/financeiro/faturamento/{id}/nfse/descarte", discard_attempt);
    route.post("/erp/financeiro/faturamento/{id}/nfse/encerramento", close_attempt);
    route.post("/erp/financeiro/faturamento/{id}/nfse/data-emissao", record_issue_date);
}

fn attempt(ctx: &FirmContext, invoice_id: i64, document_id: i64) -> AttemptRef {
    AttemptRef {
        firm_id: ctx.firm.id,
        invoice_id,
        document_id,
    }
}

pub(super) async fn discard_attempt(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<DiscardAttemptInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    nfse::discard_prepared(attempt(&ctx, id, input.document_id), &user).await?;
    Ok(Redirect::to(PATH).with(
        "status",
        "Tentativa descartada. Nada tinha sido enviado à autoridade fiscal.",
    ))
}

pub(super) async fn close_attempt(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<CloseAttemptInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let confirmed = input.confirm_no_note.unwrap_or(false);
    let target = attempt(&ctx, id, input.document_id);
    let msg = match nfse::close_attempt(&ctx.firm, target, &input.reason_text, confirmed, &user).await? {
        ClosedAttempt::NothingSent => "Tentativa encerrada. Nada tinha sido enviado à autoridade fiscal.",
        ClosedAttempt::NoteNotFound => {
            "Tentativa encerrada sem nota. Em Produção, o ActaZ não emite outra NFS-e para esta fatura."
        }
    };
    Ok(Redirect::to(PATH).with("status", msg))
}

pub(super) async fn record_issue_date(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<IssueDateInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    nfse::record_issue_date(&ctx.firm, attempt(&ctx, id, input.document_id), &input.issued_on, &user).await?;
    Ok(Redirect::to(PATH).with("status", "Data de emissão salva. A fatura foi atualizada com a NFS-e."))
}
