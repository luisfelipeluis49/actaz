use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};

pub const USE_AGENTS_PERMISSION: &str = "agentes.usar";
pub const AUDIT_AGENTS_PERMISSION: &str = "agentes.auditar";

pub const RUN_STATUS_QUEUED: &str = "queued";
pub const RUN_STATUS_RUNNING: &str = "running";
pub const RUN_STATUS_COMPLETED: &str = "completed";
pub const RUN_STATUS_PARTIAL: &str = "partial";
pub const RUN_STATUS_FAILED: &str = "failed";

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
    #[serde(skip)]
    pub title_encrypted: Encrypted<String>,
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
    pub status: String,
    #[serde(skip)]
    pub prompt_encrypted: Encrypted<String>,
    #[serde(skip)]
    pub plan_json_encrypted: Option<Encrypted<String>>,
    #[serde(skip)]
    pub answer_encrypted: Option<Encrypted<String>>,
    #[serde(skip)]
    pub citations_json_encrypted: Option<Encrypted<String>>,
    pub error_code: Option<String>,
    pub token_budget: i64,
    pub tokens_used: i64,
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
    pub objective_encrypted: Encrypted<String>,
    #[serde(skip)]
    pub output_encrypted: Option<Encrypted<String>>,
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
    pub content_encrypted: Encrypted<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    #[default]
    pub tier: Option<String>,
    pub finish_reason: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub thought_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    #[default]
    pub latency_ms: Option<i64>,
    pub request_id: Option<String>,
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
    #[serde(skip)]
    pub result_encrypted: Option<Encrypted<String>>,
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
