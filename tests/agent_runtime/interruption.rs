//! Runs to which something happens from outside while the model is answering (#393, ADR 0083).

use super::seed::{Links, one_step_plan, seed_session};
use super::{ScriptedProvider, case_tool_call, completion, enable_erp_ai, setup_firm_and_admin};
use app::models::{AgentRun, AgentSession, LegalCase, User};
use app::services::agent_run_control::{stop_run, sweep_stalled_runs};
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider,
};
use app::services::lgpd_requests::deletion::{DecisionTexts, execute_deletion_decision};
use app::services::{contact_merge, crm_retention, user_lifecycle};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::SignedDuration;

/// AI on, with jobs waiting in the queue instead of running inside the request.
pub(super) fn app_with_waiting_jobs() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

/// What happens to the run, its user or its contact.
#[derive(Clone, Copy, Debug)]
pub(super) enum Meanwhile {
    UserStops,
    /// The sweep passes, this long after now.
    SweepPasses(SignedDuration),
    MemberIsRevoked,
    LeadIsErased,
    /// The firm must keep the client's records, so the request ends in a partial anonymization.
    ClientIsAnonymized {
        request_id: i64,
        revision: i64,
    },
    ContactIsMergedInto(i64),
}

impl Meanwhile {
    /// Lets it happen now, to the run as the runner knows it.
    pub(super) async fn happen(self, run: &AgentRun) -> laravel::Result<()> {
        let (firm_id, user_id, contact_id) = (run.firm_id, run.user_id, run.contact_id);
        match self {
            Self::UserStops => {
                assert!(stop_run(firm_id, user_id, run.id).await?, "the run was in execution");
            }
            Self::SweepPasses(later) => {
                sweep_stalled_runs(laravel::now().timestamp() + later).await?;
            }
            Self::MemberIsRevoked => user_lifecycle::revoke_member_access(firm_id, user_id).await?,
            Self::LeadIsErased => {
                let erased = crm_retention::request_erasure(firm_id, contact_id.expect("a lead"), user_id);
                assert!(Box::pin(erased).await?, "nothing keeps the lead");
            }
            Self::ClientIsAnonymized { request_id, revision } => {
                let reason = "Processo judicial ativo (LGPD art. 7º, VI).";
                let texts = DecisionTexts {
                    reason,
                    response_text: None,
                    alone_reason: None,
                };
                let decision = execute_deletion_decision(firm_id, request_id, user_id, revision, "atendida", texts);
                assert_eq!(Box::pin(decision).await?.status, "negada_parcial", "the client is kept");
            }
            Self::ContactIsMergedInto(target_id) => {
                let user = User::find_or_fail(user_id).await?;
                let source_id = contact_id.expect("a contact");
                Box::pin(contact_merge::merge(&user, firm_id, source_id, target_id)).await?;
            }
        }
        Ok(())
    }
}

/// Answers from a script; during the given call something happens to the run.
pub(super) struct InterruptedProvider {
    pub script: ScriptedProvider,
    pub during_call: usize,
    pub run: AgentRun,
    pub meanwhile: Meanwhile,
}

impl InterruptedProvider {
    /// A plan, a step that reads the case and then reports, and the synthesis: four calls.
    pub(super) fn new(run: &AgentRun, case_id: i64, during_call: usize, meanwhile: Meanwhile) -> Self {
        let script = ScriptedProvider::new([
            completion(&one_step_plan(), vec![], 10, "plan"),
            completion(
                "",
                vec![case_tool_call("tc-step", "get_case_summary", case_id)],
                10,
                "step",
            ),
            completion("Resumo do processo [sem fonte vinculada]", vec![], 10, "report"),
            completion("Resposta final [sem fonte vinculada]", vec![], 10, "synthesis"),
        ]);
        Self {
            script,
            during_call,
            run: run.clone(),
            meanwhile,
        }
    }
}

impl LlmProvider for InterruptedProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async move {
            let answer = self.script.complete(request).await;
            if self.script.requests().len() == self.during_call {
                self.meanwhile.happen(&self.run).await.expect("interruption");
            }
            answer
        })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        self.script.embed(request)
    }
}

/// The administrator, an open case and a conversation about it. Plans run without waiting for an approval.
pub(super) async fn case_session() -> laravel::Result<(User, LegalCase, AgentSession)> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, title: "Ação em execução".to_string() }).await?;
    let links = Links {
        case_id: Some(case.id),
        contact_id: None,
    };
    let session = seed_session(firm.id, admin.id, links).await?;
    Ok((admin, case, session))
}

/// Executes the run to its end and returns it with the number of model calls it took.
pub(super) async fn execute(provider: &InterruptedProvider, user: &User) -> laravel::Result<(AgentRun, usize)> {
    let run = provider.run.clone();
    let ended = Box::pin(execute_run_with_budgets(provider, user, run, RuntimeBudgets::default())).await?;
    Ok((ended, provider.script.requests().len()))
}
