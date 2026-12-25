//! Contacts, leads, the client portal and the public site. The same modules as in `tests/main.rs`: `cargo test --test crm <file>::`.

#[allow(dead_code, unused_imports, reason = "each area uses part of the shared helpers")]
#[path = "../common/mod.rs"]
mod common;

#[path = "../channel_capture/mod.rs"]
mod channel_capture;
#[path = "../client_portal/mod.rs"]
mod client_portal;
#[path = "../client_registration/mod.rs"]
mod client_registration;
#[path = "../contact_consent_migration.rs"]
mod contact_consent_migration;
#[path = "../contact_key_rotation.rs"]
mod contact_key_rotation;
#[path = "../contact_match_keys/mod.rs"]
mod contact_match_keys;
#[path = "../crm_conflicts/mod.rs"]
mod crm_conflicts;
#[path = "../crm_dedupe/mod.rs"]
mod crm_dedupe;
#[path = "../crm_fee_engine.rs"]
mod crm_fee_engine;
#[path = "../crm_funnel/mod.rs"]
mod crm_funnel;
#[path = "../crm_funnel_migration.rs"]
mod crm_funnel_migration;
#[path = "../crm_intake_checklists.rs"]
mod crm_intake_checklists;
#[path = "../crm_proposals/mod.rs"]
mod crm_proposals;
#[path = "../crm_reports/mod.rs"]
mod crm_reports;
#[path = "../crm_retention/mod.rs"]
mod crm_retention;
#[path = "../crm_supervision/mod.rs"]
mod crm_supervision;
#[path = "../follow_ups/mod.rs"]
mod follow_ups;
#[path = "../marketing_site.rs"]
mod marketing_site;
#[path = "../own_website/mod.rs"]
mod own_website;
#[path = "../site/mod.rs"]
mod site;
#[path = "../site_identity/mod.rs"]
mod site_identity;
#[path = "../site_seo.rs"]
mod site_seo;
#[path = "../site_theme/mod.rs"]
mod site_theme;
