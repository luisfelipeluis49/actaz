use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::{LenientEncrypted, Unreadable};

pub const USE_AGENTS_PERMISSION: &str = "agentes.usar";
pub const AUDIT_AGENTS_PERMISSION: &str = "agentes.auditar";

pub const RUN_STATUS_QUEUED: &str = "queued";
pub const RUN_STATUS_AWAITING_APPROVAL: &str = "aguardando_aprovacao";
pub const RUN_STATUS_RUNNING: &str = "running";
pub const RUN_STATUS_COMPLETED: &str = "completed";
pub const RUN_STATUS_PARTIAL: &str = "partial";
pub const RUN_STATUS_FAILED: &str = "failed";
pub const RUN_STATUS_CANCELLED: &str = "cancelled";

pub const PROPOSAL_KIND_CREATE_TASK: &str = "create_task";
pub const PROPOSAL_KIND_SAVE_VAULT_DRAFT: &str = "save_vault_draft";
pub const PROPOSAL_KIND_PROPOSE_MEMORY: &str = "propose_memory";
pub const PROPOSAL_KIND_IMPORT_EXTERNAL_FILE: &str = "importar_arquivo_externo";
pub const PROPOSAL_KIND_CREATE_APPOINTMENT: &str = "create_appointment";
pub const PROPOSAL_KIND_REGISTER_INTERACTION: &str = "register_interaction";
pub const PROPOSAL_KIND_LOG_TIME_ENTRY: &str = "log_time_entry";

/// The one source type of a tool call that is not indexed for the search (`rag_chunk`): a contact the tool returned.
/// Contact erasure and contact merge follow it to the runs that read the contact (#393).
pub const SOURCE_CONTACT: &str = "contact";

pub const PROPOSAL_STATUS_PENDING: &str = "pending";
pub const PROPOSAL_STATUS_APPROVED: &str = "approved";
pub const PROPOSAL_STATUS_REJECTED: &str = "rejected";

pub const SUBTASK_STATUS_QUEUED: &str = "queued";
pub const SUBTASK_STATUS_RUNNING: &str = "running";
pub const SUBTASK_STATUS_DONE: &str = "done";
pub const SUBTASK_STATUS_FAILED: &str = "failed";

#[model]
pub struct AgentSession {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    #[serde(skip)]
    pub title_encrypted: LenientEncrypted<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl AgentSession {
    pub async fn find_owned(user_id: i64, firm_id: i64, session_id: i64) -> laravel::Result<Self> {
        Self::query()
            .filter(Self::id.eq(session_id) & Self::firm_id.eq(firm_id) & Self::user_id.eq(user_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }

    pub async fn find_in_firm(firm_id: i64, session_id: i64) -> laravel::Result<Self> {
        Self::query()
            .filter(Self::id.eq(session_id) & Self::firm_id.eq(firm_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }
}

impl AgentRun {
    /// The plan of the run. A stored one that no key opens is a fault to tell, never "no plan" (#519).
    pub fn plan_json(&self) -> Result<Option<&str>, Unreadable> {
        let plan = self.plan_json_encrypted.read("agent_runs", self.id)?;
        Ok(plan.map(String::as_str))
    }

    pub fn answer(&self) -> Result<Option<&str>, Unreadable> {
        let answer = self.answer_encrypted.read("agent_runs", self.id)?;
        Ok(answer.map(String::as_str))
    }

    pub fn citations_json(&self) -> Result<Option<&str>, Unreadable> {
        let citations = self.citations_json_encrypted.read("agent_runs", self.id)?;
        Ok(citations.map(String::as_str))
    }
}

pub struct AgentSessionPolicy;

#[policy]
impl AgentSessionPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, USE_AGENTS_PERMISSION)
            .await
            .unwrap_or(false)
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, USE_AGENTS_PERMISSION)
            .await
            .unwrap_or(false)
    }

    /// Sessions are private to their creator in #52; firm admins cannot read other users' sessions.
    pub async fn view(user: &User, session: &AgentSession) -> bool {
        session.user_id == user.id
            && FirmUser::user_has_permission(user.id, session.firm_id, USE_AGENTS_PERMISSION)
                .await
                .unwrap_or(false)
    }

    /// Audit view (#54): accessible to the session owner (with `agentes.usar`) or any firm user
    /// holding `agentes.auditar`.
    pub async fn audit(user: &User, session: &AgentSession) -> bool {
        if session.user_id == user.id
            && FirmUser::user_has_permission(user.id, session.firm_id, USE_AGENTS_PERMISSION)
                .await
                .unwrap_or(false)
        {
            return true;
        }
        FirmUser::user_has_permission(user.id, session.firm_id, AUDIT_AGENTS_PERMISSION)
            .await
            .unwrap_or(false)
    }
}

#[model]
pub struct AgentRun {
    pub id: i64,
    pub firm_id: i64,
    pub session_id: i64,
    pub user_id: i64,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub status: String,
    #[serde(skip)]
    pub prompt_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub plan_json_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub answer_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub citations_json_encrypted: LenientEncrypted<String>,
    pub error_code: Option<String>,
    pub token_budget: i64,
    pub tokens_used: i64,
    pub workflow_key: Option<String>,
    pub prompt_version: Option<String>,
    #[default]
    pub routing_mode: String,
    #[default]
    pub plan_revision: i64,
    pub plan_approved_by_id: Option<i64>,
    pub plan_approved_at: Option<Timestamp>,
    #[default]
    pub plan_auto_approved: bool,
    pub plan_cancelled_by_id: Option<i64>,
    pub plan_cancelled_at: Option<Timestamp>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct AgentSubtask {
    pub id: i64,
    pub firm_id: i64,
    pub run_id: i64,
    pub agent_type: String,
    pub status: String,
    #[serde(skip)]
    pub objective_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub output_encrypted: LenientEncrypted<String>,
    pub error_message: Option<String>,
    pub steps_used: i32,
    pub tokens_used: i64,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "agent_messages")]
pub struct AgentMessageRecord {
    pub id: i64,
    pub firm_id: i64,
    pub session_id: i64,
    pub run_id: i64,
    pub subtask_id: Option<i64>,
    pub role: String,
    #[serde(skip)]
    pub content_encrypted: LenientEncrypted<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    #[default]
    pub tier: Option<String>,
    #[default]
    pub requested_tier: Option<String>,
    #[default]
    pub routing_purpose: Option<String>,
    #[default]
    pub routing_reason_code: Option<String>,
    #[default]
    pub routing_capped: bool,
    #[default]
    pub routing_degraded: bool,
    #[default]
    pub routing_escalated: bool,
    #[default]
    pub fallback_used: bool,
    pub finish_reason: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub thought_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    #[default]
    pub latency_ms: Option<i64>,
    pub request_id: Option<String>,
    #[default]
    pub attachments_json: Option<String>,
    pub created_at: Timestamp,
}

#[model(table = "agent_run_attachments")]
pub struct AgentRunAttachment {
    pub id: i64,
    pub firm_id: i64,
    pub session_id: i64,
    pub run_id: i64,
    pub vault_document_id: i64,
    pub mime_type: String,
    pub size_bytes: i64,
    pub created_at: Timestamp,
}

#[model(table = "ai_usage_events")]
pub struct AiUsageEvent {
    pub id: i64,
    pub firm_id: i64,
    pub purpose: String,
    pub tier: String,
    pub model: Option<String>,
    pub total_tokens: i64,
    pub created_at: Timestamp,
}

#[model]
pub struct AgentToolCall {
    pub id: i64,
    pub firm_id: i64,
    pub run_id: i64,
    pub subtask_id: i64,
    pub tool_name: String,
    pub argument_ids_json: String,
    #[default]
    pub cited_refs_json: Option<String>,
    pub outcome: String,
    #[default]
    #[serde(skip)]
    pub result_encrypted: LenientEncrypted<String>,
    pub created_at: Timestamp,
}

#[model(table = "agent_tool_call_cases")]
pub struct AgentToolCallCase {
    pub firm_id: i64,
    #[key]
    pub tool_call_id: i64,
    pub run_id: i64,
    pub legal_case_id: i64,
    pub created_at: Timestamp,
}

#[model(table = "agent_tool_call_sources")]
pub struct AgentToolCallSource {
    pub firm_id: i64,
    #[key]
    pub tool_call_id: i64,
    pub run_id: i64,
    pub source_type: String,
    pub source_id: i64,
    pub legal_case_id: Option<i64>,
    pub created_at: Timestamp,
}

#[model]
pub struct AgentPlanRevision {
    pub id: i64,
    pub firm_id: i64,
    pub run_id: i64,
    pub user_id: i64,
    pub revision: i64,
    pub action: String,
    #[default]
    #[serde(skip)]
    pub before_plan_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub after_plan_encrypted: LenientEncrypted<String>,
    pub created_at: Timestamp,
}

#[model]
pub struct AgentProposal {
    pub id: i64,
    pub firm_id: i64,
    pub session_id: i64,
    pub run_id: i64,
    pub subtask_id: i64,
    pub legal_case_id: Option<i64>,
    pub agent_type: String,
    pub kind: String,
    #[default]
    pub status: String,
    #[serde(skip)]
    pub title_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub payload_encrypted: LenientEncrypted<String>,
    #[default]
    pub payload_hash: Option<String>,
    pub decided_by_id: Option<i64>,
    pub decided_at: Option<Timestamp>,
    pub executed_record_type: Option<String>,
    pub executed_record_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct AgentProposalPolicy;

#[policy]
impl AgentProposalPolicy {
    pub async fn decide(user: &User, proposal: &AgentProposal) -> bool {
        let Some(session) = AgentSession::query()
            .filter(AgentSession::id.eq(proposal.session_id) & AgentSession::firm_id.eq(proposal.firm_id))
            .first()
            .await
            .ok()
            .flatten()
        else {
            return false;
        };
        session.user_id == user.id
            && FirmUser::user_has_permission(user.id, proposal.firm_id, USE_AGENTS_PERMISSION)
                .await
                .unwrap_or(false)
    }
}
