//! The assistant's tools and actions (#393), called the way a run calls them and with the fake provider.

use super::setup_firm_and_admin;
use app::models::contact_interaction::ContactInteraction;
use app::models::legal_case::CaseText;
use app::models::{
    AgentProposal, AgentRun, AgentSession, AgentSubtask, Appointment, Contact, Firm, LegalCase, Task, User,
};
use app::services::agent_runtime::SubagentType;
use app::services::agent_runtime::proposals::{ProposalDecisionOutcome, approve_proposal};
use app::services::agent_runtime::tools::{ToolExecutionOutput, execute_tool};
use app::services::agents::{FakeLlmProvider, ToolCall};
use laravel::db::query;
use laravel::model::create;
use serde_json::{Value, json};

mod actions;
mod agenda;
mod agreed_fees;
mod approvals;
mod calculators;
mod cases;
mod contacts;
mod court_events;
mod deadlines;
mod erasure;
mod finance;
mod funnel;
mod obligations;
mod open_titles;
mod prompts;
mod publications;
mod runs;
mod specs;
mod stalled_cases;
mod timesheets;

/// A Wednesday, noon in São Paulo, far from anything the seeders create.
const WEDNESDAY: &str = "2029-03-14T15:00:00Z";
const OPEN_NUMBER: &str = "1000123-35.2024.8.26.0100";
const SEALED_NUMBER: &str = "0001234-32.2023.5.02.0001";
/// The real text of [`sealed_case`]. None of it may ever reach a tool result.
const SEALED_TEXTS: [&str; 4] = [
    "TITULO_EM_SEGREDO",
    SEALED_NUMBER,
    "ASSUNTO_EM_SEGREDO",
    "PARTE_EM_SEGREDO",
];

/// A running step of `user`'s assistant: where a tool call comes from.
struct Desk<'a> {
    user: &'a User,
    run: AgentRun,
    subtask: AgentSubtask,
}

impl<'a> Desk<'a> {
    /// A step of a run that is linked to no case.
    async fn open(firm: &Firm, user: &'a User) -> laravel::Result<Self> {
        Self::about(firm, user, None).await
    }

    async fn about(firm: &Firm, user: &'a User, case_id: Option<i64>) -> laravel::Result<Self> {
        let session = create!(AgentSession {
            firm_id: firm.id,
            user_id: user.id,
            legal_case_id: case_id,
            title_encrypted: "Conversa de teste".to_string(),
        })
        .await?;
        let run = create!(AgentRun {
            firm_id: firm.id,
            session_id: session.id,
            user_id: user.id,
            legal_case_id: case_id,
            status: "running".to_string(),
            prompt_encrypted: "Pedido de teste".to_string(),
            token_budget: 10_000,
            tokens_used: 0,
        })
        .await?;
        let subtask = create!(AgentSubtask {
            firm_id: firm.id,
            run_id: run.id,
            agent_type: "processo".to_string(),
            status: "running".to_string(),
            objective_encrypted: "Objetivo de teste".to_string(),
            steps_used: 0,
            tokens_used: 0,
        })
        .await?;
        Ok(Self { user, run, subtask })
    }

    /// Calls the tool as the first agent that has it.
    async fn call(&self, tool: &str, arguments: Value) -> laravel::Result<ToolExecutionOutput> {
        let agent = SubagentType::ALL
            .into_iter()
            .find(|agent| agent.allowed_tools().contains(&tool))
            .expect("an agent with this tool");
        let call = ToolCall {
            id: "call-1".to_string(),
            name: tool.to_string(),
            arguments,
        };
        Box::pin(execute_tool(
            self.user,
            self.run.firm_id,
            self.run.id,
            self.subtask.id,
            agent,
            self.run.legal_case_id,
            &FakeLlmProvider,
            "fake-embedding-v1",
            &call,
        ))
        .await
    }

    /// Calls the tool and expects this outcome.
    async fn expect(&self, outcome: &str, tool: &str, arguments: Value) -> laravel::Result<ToolExecutionOutput> {
        let output = self.call(tool, arguments.clone()).await?;
        assert_eq!(output.outcome, outcome, "{tool} {arguments}: {}", output.result);
        Ok(output)
    }

    /// Calls a tool that proposes an action and returns the proposal it recorded.
    async fn propose(&self, tool: &str, arguments: Value) -> laravel::Result<AgentProposal> {
        let output = self.expect("ok", tool, arguments).await?;
        assert_eq!(output.result["status"], "pending_approval");
        let proposal_id = output.result["proposal_id"].as_i64().expect("proposal id");
        AgentProposal::find_or_fail(proposal_id).await
    }

    async fn proposal_count(&self) -> laravel::Result<u64> {
        AgentProposal::query()
            .filter(AgentProposal::run_id.eq(self.run.id))
            .count()
            .await
    }
}

/// Approves the proposal as `user` and returns the type and the id of the record it created.
async fn approve(user: &User, proposal: &AgentProposal) -> laravel::Result<(String, i64)> {
    let decision = Box::pin(approve_proposal(user, proposal.firm_id, proposal.id)).await?;
    match decision {
        ProposalDecisionOutcome::Approved { record_type, record_id } => Ok((record_type, record_id)),
        ProposalDecisionOutcome::Rejected => panic!("the proposal was rejected"),
    }
}

/// The status a refused approval answers with.
async fn refusal(user: &User, firm_id: i64, proposal_id: i64) -> u16 {
    let refused = Box::pin(approve_proposal(user, firm_id, proposal_id)).await.err();
    refused.expect("a refused approval").status().as_u16()
}

/// A case under segredo de justiça that administrators may see, with [`SEALED_TEXTS`] as its text.
async fn sealed_case(firm_id: i64) -> laravel::Result<LegalCase> {
    let mut case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Temporário".to_string(),
    })
    .await?;
    let [title, number, subject, opposing_party] = SEALED_TEXTS.map(str::to_string);
    let text = CaseText {
        title,
        case_number: Some(number),
        subject: Some(subject),
        opposing_party: Some(opposing_party),
        description: None,
    };
    case.write_text(text, true).await?;
    Ok(case)
}

/// Neither the result nor the sources of a call may hold `texts`.
fn assert_not_disclosed(output: &ToolExecutionOutput, texts: &[&str]) {
    let answered = json!([output.result, output.citations]).to_string();
    for text in texts {
        assert!(!answered.contains(text), "the tool disclosed {text}: {answered}");
    }
}

/// How many records a list describes, and how many it only counts because their case is restricted.
fn listed_and_restricted(output: &ToolExecutionOutput) -> (i64, i64) {
    let number = |key: &str| output.result[key].as_i64().expect("a number");
    (number("total"), number("restricted_count"))
}

/// An open case and a client of the firm, for the actions that need them.
async fn case_and_client(firm_id: i64) -> laravel::Result<(LegalCase, Contact)> {
    let client = create!(Contact::factory() {
        firm_id: firm_id,
        contact_type: "client",
        name: "Marina Prado".to_string(),
    })
    .await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Ação de despejo".to_string(),
        contact_id: Some(client.id),
    })
    .await?;
    Ok((case, client))
}

/// Every action of #393, with arguments its module accepts on [`WEDNESDAY`].
fn valid_actions(case_id: i64, contact_id: i64) -> [(&'static str, Value); 4] {
    let appointment = json!({
        "title": "Reunião com a cliente",
        "date": "2029-03-16",
        "start_time": "14:00",
        "location": "Sala 2",
        "description": "Levar a procuração",
        "legal_case_id": case_id,
        "contact_id": contact_id,
    });
    let interaction = json!({
        "contact_id": contact_id,
        "channel": "ligacao",
        "summary": "Confirmou o envio dos documentos",
    });
    let hours = json!({ "legal_case_id": case_id, "minutes": 90, "description": "Preparação da audiência" });
    let reminder = json!({ "title": "Ligar para a Marina", "due_on": "2029-03-15", "priority": "high" });
    [
        ("propose_appointment", appointment),
        ("propose_interaction", interaction),
        ("propose_time_entry", hours),
        ("propose_case_task", reminder),
    ]
}

/// How many appointments, interactions, time entries and tasks the firm has, in the order of [`valid_actions`].
async fn records(firm_id: i64) -> laravel::Result<[u64; 4]> {
    let entries = query!("SELECT count(*) FROM time_entries WHERE firm_id = {firm_id}")
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
    Ok([
        Appointment::query()
            .filter(Appointment::firm_id.eq(firm_id))
            .count()
            .await?,
        ContactInteraction::query()
            .filter(ContactInteraction::firm_id.eq(firm_id))
            .count()
            .await?,
        entries.unsigned_abs(),
        Task::query().filter(Task::firm_id.eq(firm_id)).count().await?,
    ])
}
