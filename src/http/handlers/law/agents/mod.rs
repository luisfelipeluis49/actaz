//! Assistente de IA no ERP (#52, ADR 0048).

use std::collections::HashMap;
use std::future::IntoFuture;

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::queue::dispatch;
use laravel::storage;
use laravel::validation::{InvalidInput, ValidatesRequest};
use serde_json::{Value, json};

use crate::config::filesystems::VAULT_DISK;
use crate::config::services::{Gemini, LegalWorkflows};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::jobs::RunAgentSession;
use crate::models::agent_runtime::{
    AUDIT_AGENTS_PERMISSION, RUN_STATUS_AWAITING_APPROVAL, RUN_STATUS_CANCELLED, RUN_STATUS_QUEUED,
};
use crate::models::{
    AgentPlanRevision, AgentProposal, AgentRun, AgentRunAttachment, AgentSession, AgentSessionPolicy, AgentSubtask,
    Contact, ContactPolicy, FirmUser, LegalCase, LegalCasePolicy, User, record_activity,
};
use crate::services::agent_routing::{
    self, FirmMonthlyUsage, FirmRoutingSettings, RoutingFeatures, RoutingPurpose, UserRoutingMode,
};
use crate::services::agent_run_creation::{CreatedRun, NewRequest, NewSession, continue_session, start_session};
use crate::services::agent_runtime::{
    LegalWorkflowKey, LegalWorkflowSpec, MAX_SUBTASKS, StoredCitations, SubagentType, SubtaskPlan, erp_ai_off,
    erp_ai_off_notice, legal_workflow_catalog, list_visible_cases_for_picker, proposals, workflow_spec_from_opt,
};
use crate::services::connectors::ConnectorTransport;
use crate::services::vault::{self, MAX_DOCUMENT_BYTES};
use crate::support::lenient_encrypted::{LenientEncrypted, UNREADABLE_TEXT, is_placeholder, shown};

use super::secure_upload::{self, SecureFile, SecureMultipartRequest};

mod client;
mod helpers;
mod panel;
mod plan;
mod proposal_decisions;
mod record_links;
mod run_rows;
mod run_view;
mod runs;
mod sessions;
mod stop;

use client::Client;
use helpers::*;
pub use panel::*;
pub use plan::*;
pub use proposal_decisions::*;
pub use runs::*;
pub use sessions::*;
pub use stop::*;

const BASE_PATH: &str = "/erp/juridico/agentes";

pub const MAX_ATTACHMENTS_PER_RUN: usize = 5;

pub const MAX_INLINE_REQUEST_RAW_BYTES: usize = 15 * 1024 * 1024;

fn validate_attachments_for_case(files: &[SecureFile], linked_case: Option<&LegalCase>) -> laravel::Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    if linked_case.is_some_and(|c| c.is_sealed) {
        return Err(invalid_field(
            "attachments",
            "Arquivos vinculados a processos em segredo de justiça não podem ser enviados ao Assistente de IA.",
        ));
    }
    for file in files {
        if vault::sniff_multimodal_mime(&file.bytes, file.content_type.as_deref()).is_none() {
            return Err(invalid_field(
                "attachments",
                "Formato de arquivo não suportado. Envie PDF, imagem (JPEG, PNG, WebP, HEIC) ou áudio (MP3, WAV, M4A, OGG, WebM).",
            ));
        }
    }
    Ok(())
}
