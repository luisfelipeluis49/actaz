//! What every `propose_*` tool shares: whether the run may propose, what a module's refusal tells the model, and how a
//! proposal is recorded.

use laravel::http::StatusCode;
use laravel::validation::InvalidInput;

use super::*;
use crate::models::agent_runtime::SOURCE_CONTACT;
use crate::services::agent_runtime::proposals::record_proposal;

pub(super) const PROPOSALS_DISABLED: &str =
    "Ferramentas de proposta estão desabilitadas no modo de execução automática somente leitura.";

/// A validated proposal, ready to be recorded.
pub(super) struct PreparedProposal {
    pub(super) case_id: Option<i64>,
    /// The contact whose data the proposal holds. Erasing the contact scrubs the proposal through it.
    pub(super) contact_id: Option<i64>,
    pub(super) kind: &'static str,
    /// What the person reads before approving.
    pub(super) summary: String,
    pub(super) payload_json: String,
    pub(super) title: String,
    /// Include `legal_case_id` in the tool result (case-scoped proposals only).
    pub(super) echo_case_id: bool,
}

/// A run that may propose, with the case the proposal is about.
pub(super) struct Proposing {
    pub(super) run: AgentRun,
    pub(super) case: Option<Box<OpenCase>>,
}

/// The run, unless it may not propose anything, or not for `case_id`.
pub(super) async fn proposing_run(ctx: &ToolContext<'_>, case_id: Option<i64>) -> Result<Proposing, ToolStop> {
    let run = AgentRun::query()
        .filter(AgentRun::firm_id.eq(ctx.firm_id) & AgentRun::id.eq(ctx.run_id))
        .first()
        .await?
        .ok_or_else(|| not_found_output("Execução não encontrada."))?;
    if run.plan_auto_approved {
        return Err(denied_output(PROPOSALS_DISABLED).into());
    }
    let case = match case_id {
        Some(case_id) => Some(cases::open_case(ctx, case_id).await.map_err(without_citations)?),
        None => None,
    };
    Ok(Proposing { run, case })
}

/// Proposals never cite a sealed case, even by placeholder.
fn without_citations(stop: ToolStop) -> ToolStop {
    match stop {
        ToolStop::Answer(output) => ToolExecutionOutput {
            citations: Vec::new(),
            ..*output
        }
        .into(),
        failure => failure,
    }
}

/// What a module's own rules answered, put to the model so it can correct the call or tell the user. Anything that is
/// not a refusal stays a failure.
pub(super) fn refusal(error: laravel::Error) -> ToolStop {
    if let Some(invalid) = error.downcast_ref::<InvalidInput>() {
        let message = invalid.errors().values().flatten().next();
        return error_output(message.map_or("Dados inválidos.", String::as_str)).into();
    }
    match error.status() {
        StatusCode::FORBIDDEN => denied_output("O usuário não tem permissão para esta ação.").into(),
        StatusCode::NOT_FOUND => not_found_output("Registro não encontrado.").into(),
        _ => ToolStop::Failure(error),
    }
}

pub(super) async fn record(ctx: &ToolContext<'_>, run: &AgentRun, prepared: PreparedProposal) -> ToolResult {
    let proposal = record_proposal(
        ctx.firm_id,
        run.session_id,
        run.id,
        ctx.subtask_id,
        prepared.case_id,
        ctx.agent_type.as_str(),
        prepared.kind,
        &prepared.summary,
        &prepared.payload_json,
    )
    .await
    .map_err(refusal)?;

    let mut result = json!({
        "proposal_id": proposal.id,
        "status": "pending_approval",
        "kind": prepared.kind,
        "title": prepared.title,
    });
    if prepared.echo_case_id {
        result["legal_case_id"] = json!(prepared.case_id);
    }
    Ok(ToolExecutionOutput {
        touched_case_ids: prepared.case_id.into_iter().collect(),
        touched_sources: prepared
            .contact_id
            .map(|id| (SOURCE_CONTACT.to_string(), id, None))
            .into_iter()
            .collect(),
        ..ToolExecutionOutput::bare("ok", result)
    })
}

/// Closes a summary with the contact and the case the proposal is about.
pub(super) fn about(contact_name: Option<&str>, case: Option<&OpenCase>) -> String {
    let contact = contact_name.map(|name| format!(" — contato: {name}"));
    let case = case.map(|case| format!(" — processo: {}", case.title));
    contact.unwrap_or_default() + &case.unwrap_or_default()
}

pub(super) fn payload_json<T: Serialize>(payload: &T) -> String {
    serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string())
}

/// A required title of at most 255 bytes, as the tables behind the proposals store it.
pub(super) fn title_arg(args: &Value) -> Option<String> {
    plain_arg(args, "title").filter(|title| title.len() <= 255)
}
