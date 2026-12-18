//! A data subject's erasure request on a case's data (#105, #81 F5 item 7). ADR 0019, `docs/domain/retention.md`.
//!
//! While the retention period runs, the request is refused and the refusal and its reason are logged. Case data
//! is processed "para o exercício regular de direitos em processo judicial, administrativo ou arbitral" (Lei
//! 13.709/2018, Art. 7º VI; Art. 11 II d for sensitive data), not on consent, so the right of Art. 18 VI
//! ("eliminação dos dados pessoais tratados com o consentimento do titular, exceto nas hipóteses previstas no art.
//! 16") does not reach it, and Art. 18 IV covers only "dados desnecessários, excessivos ou tratados em
//! desconformidade". Once the period has ended, the request is accepted and the case's data under a retention
//! period is purged at once (`services::retention::purge_case`).
//!
//! The log holds ids, dates and a reason code only: never the requester's identity or any case text.

use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::time::civil;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{LegalCase, LegalCasePolicy, User, record_activity};
use crate::services::retention::{self, ErasureDecision};

/// The legal basis cited in every refusal.
pub const REFUSAL_LEGAL_BASIS: &str = "LGPD art. 7º VI e art. 11 II d; art. 16 I; art. 18 IV e VI";

#[laravel::input]
#[validate(authenticated)]
pub struct ErasureRequestInput {
    #[validate(
        required.message("Informe a data em que o pedido foi recebido."),
        date.message("Informe uma data válida.")
    )]
    pub received_on: civil::Date,
    pub requested_by_user_id: Option<i64>,
}

/// The audit entry and user message for a request: refused while data is retained, fulfilled once it ended.
struct ErasureOutcome {
    action: &'static str,
    metadata: serde_json::Value,
    status: String,
}

async fn erasure_outcome(
    legal_case: &LegalCase,
    today: civil::Date,
    received_on: &str,
) -> laravel::Result<ErasureOutcome> {
    Ok(match ErasureDecision::for_case(legal_case, today) {
        ErasureDecision::RetentionNotStarted => not_started_outcome(received_on),
        ErasureDecision::RetentionRunning { until } => running_outcome(received_on, until),
        ErasureDecision::RetentionEnded { on } => {
            let report = retention::purge_case(today, legal_case).await?;
            fulfilled_outcome(received_on, on, &report)
        }
    })
}

fn not_started_outcome(received_on: &str) -> ErasureOutcome {
    ErasureOutcome {
        action: "lgpd.erasure_refused",
        metadata: json!({
            "received_on": received_on,
            "reason": "retention_not_started",
            "legal_basis": REFUSAL_LEGAL_BASIS,
            "retained_until": null,
        }),
        status: "Pedido de eliminação recusado: o processo não foi arquivado definitivamente, e os dados são tratados \
                 para o exercício regular de direitos (LGPD, art. 7º, VI). O prazo de retenção de 5 anos só começa no \
                 arquivamento. A recusa foi registrada."
            .to_string(),
    }
}

fn running_outcome(received_on: &str, until: civil::Date) -> ErasureOutcome {
    ErasureOutcome {
        action: "lgpd.erasure_refused",
        metadata: json!({
            "received_on": received_on,
            "reason": "retention_period_running",
            "legal_basis": REFUSAL_LEGAL_BASIS,
            "retained_until": until.to_string(),
        }),
        status: format!(
            "Pedido de eliminação recusado: os dados são conservados para o exercício regular de direitos \
             (LGPD, art. 7º, VI) até {}. A recusa foi registrada.",
            until.strftime("%d/%m/%Y")
        ),
    }
}

fn fulfilled_outcome(received_on: &str, ended_on: civil::Date, report: &retention::PurgeReport) -> ErasureOutcome {
    ErasureOutcome {
        action: "lgpd.erasure_fulfilled",
        metadata: json!({
            "received_on": received_on,
            "retention_ended_on": ended_on.to_string(),
            "publications_scrubbed": report.publications_scrubbed,
            "revisions_deleted": report.revisions_deleted,
            "views_deleted": report.views_deleted,
            "vault_documents_erased": report.vault_documents_erased,
        }),
        status: "Pedido de eliminação atendido: o prazo de retenção terminou e os dados sujeitos a ele foram \
                 eliminados."
            .to_string(),
    }
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<ErasureRequestInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::handle_erasure_request, &legal_case)
        .await?;
    crate::services::sod::enforce(
        ctx.firm.id,
        user.id,
        input.requested_by_user_id,
        crate::services::sod::SodRule::ErasureRequestDecide,
        "LegalCase",
        legal_case.id,
    )
    .await?;

    let today = retention::today()?;
    let received_on = input.received_on.to_string();
    let outcome = erasure_outcome(&legal_case, today, &received_on).await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        outcome.action,
        Some("LegalCase"),
        Some(legal_case.id),
        outcome.metadata,
    )
    .await?;

    Ok(Redirect::back().with("status", outcome.status))
}
