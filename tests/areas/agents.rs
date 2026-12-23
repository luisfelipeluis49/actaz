//! The assistant, AI providers, redaction, research and WhatsApp. The same modules as in `tests/main.rs`: `cargo test --test agents <file>::`.

#[allow(dead_code, unused_imports, reason = "each area uses part of the shared helpers")]
#[path = "../common/mod.rs"]
mod common;

#[path = "../agent_routing/mod.rs"]
mod agent_routing;
#[path = "../agent_runtime/mod.rs"]
mod agent_runtime;
#[path = "../case_act_explanations/mod.rs"]
mod case_act_explanations;
#[path = "../connectors/mod.rs"]
mod connectors;
#[path = "../document_validation/mod.rs"]
mod document_validation;
#[path = "../draft_lint/mod.rs"]
mod draft_lint;
#[path = "../federal_legislation/mod.rs"]
mod federal_legislation;
#[path = "../legal_authorities/mod.rs"]
mod legal_authorities;
#[path = "../legal_workflows/mod.rs"]
mod legal_workflows;
#[path = "../llm_path_guard.rs"]
mod llm_path_guard;
#[path = "../llm_provider/mod.rs"]
mod llm_provider;
#[path = "../llm_redaction_guard.rs"]
mod llm_redaction_guard;
#[path = "../mcp/mod.rs"]
mod mcp;
#[path = "../multimodal_input/mod.rs"]
mod multimodal_input;
#[path = "../pii_redaction.rs"]
mod pii_redaction;
#[path = "../pii_redaction_runtime.rs"]
mod pii_redaction_runtime;
#[path = "../pii_redaction_services.rs"]
mod pii_redaction_services;
#[path = "../pii_redaction_whatsapp.rs"]
mod pii_redaction_whatsapp;
#[path = "../rag_memory/mod.rs"]
mod rag_memory;
#[path = "../whatsapp_assistant/mod.rs"]
mod whatsapp_assistant;
#[path = "../whatsapp_phone_hash.rs"]
mod whatsapp_phone_hash;
