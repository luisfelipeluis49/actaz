//! Users, tenancy, privacy, documents, reports and the public API. The same modules as in `tests/main.rs`: `cargo test --test platform <file>::`.

#[allow(dead_code, unused_imports, reason = "each area uses part of the shared helpers")]
#[path = "../common/mod.rs"]
mod common;

#[path = "../api.rs"]
mod api;
#[path = "../column_encryption_binding.rs"]
mod column_encryption_binding;
#[path = "../confidentiality_lgpd/mod.rs"]
mod confidentiality_lgpd;
#[path = "../db_role_check.rs"]
mod db_role_check;
#[path = "../document_templates/mod.rs"]
mod document_templates;
#[path = "../erasure/mod.rs"]
mod erasure;
#[path = "../erp_home/mod.rs"]
mod erp_home;
#[path = "../error_pages.rs"]
mod error_pages;
#[path = "../ged_lifecycle/mod.rs"]
mod ged_lifecycle;
#[path = "../global_search/mod.rs"]
mod global_search;
#[path = "../key_rotation/mod.rs"]
mod key_rotation;
#[path = "../lgpd_requests/mod.rs"]
mod lgpd_requests;
#[path = "../member_handover/mod.rs"]
mod member_handover;
#[path = "../nav_access.rs"]
mod nav_access;
#[path = "../notifications/mod.rs"]
mod notifications;
#[path = "../oab_registrations.rs"]
mod oab_registrations;
#[path = "../outbound_webhooks.rs"]
mod outbound_webhooks;
#[path = "../password_recovery/mod.rs"]
mod password_recovery;
#[path = "../portuguese_messages.rs"]
mod portuguese_messages;
#[path = "../production_start/mod.rs"]
mod production_start;
#[path = "../public_api.rs"]
mod public_api;
#[path = "../record_options.rs"]
mod record_options;
#[path = "../registration.rs"]
mod registration;
#[path = "../reports.rs"]
mod reports;
#[path = "../retention/mod.rs"]
mod retention;
#[path = "../scheduled_reports.rs"]
mod scheduled_reports;
#[path = "../session_ending/mod.rs"]
mod session_ending;
#[path = "../signatures/mod.rs"]
mod signatures;
#[path = "../tenancy_and_rbac/mod.rs"]
mod tenancy_and_rbac;
#[path = "../two_factor_reset.rs"]
mod two_factor_reset;
#[path = "../unreadable_key_rotation.rs"]
mod unreadable_key_rotation;
#[path = "../unreadable_texts/mod.rs"]
mod unreadable_texts;
#[path = "../user_lifecycle/mod.rs"]
mod user_lifecycle;
#[path = "../vault/mod.rs"]
mod vault;
