//! Cases, deadlines, calendars, hearings and publications. The same modules as in `tests/main.rs`: `cargo test --test law <file>::`.

#[allow(dead_code, unused_imports, reason = "each area uses part of the shared helpers")]
#[path = "../common/mod.rs"]
mod common;

#[path = "../agenda/mod.rs"]
mod agenda;
#[path = "../caderno_reconciliation.rs"]
mod caderno_reconciliation;
#[path = "../calculators.rs"]
mod calculators;
#[path = "../case_calendars.rs"]
mod case_calendars;
#[path = "../court_calendar/mod.rs"]
mod court_calendar;
#[path = "../court_calendar_2027.rs"]
mod court_calendar_2027;
#[path = "../court_calendar_engine.rs"]
mod court_calendar_engine;
#[path = "../court_calendar_expanded.rs"]
mod court_calendar_expanded;
#[path = "../criminal_deadlines/mod.rs"]
mod criminal_deadlines;
#[path = "../deadline_changes/mod.rs"]
mod deadline_changes;
#[path = "../deadline_engine/mod.rs"]
mod deadline_engine;
#[path = "../deadline_engine_corrections/mod.rs"]
mod deadline_engine_corrections;
#[path = "../deadline_engine_round2/mod.rs"]
mod deadline_engine_round2;
#[path = "../deadline_round2_http/mod.rs"]
mod deadline_round2_http;
#[path = "../deadline_workflow/mod.rs"]
mod deadline_workflow;
#[path = "../deadlines/mod.rs"]
mod deadlines;
#[path = "../djen_source.rs"]
mod djen_source;
#[path = "../document_obligations/mod.rs"]
mod document_obligations;
#[path = "../domicilio/mod.rs"]
mod domicilio;
#[path = "../hearings/mod.rs"]
mod hearings;
#[path = "../jurimetrics/mod.rs"]
mod jurimetrics;
#[path = "../legal_cases/mod.rs"]
mod legal_cases;
#[path = "../process_monitoring/mod.rs"]
mod process_monitoring;
#[path = "../publication_reviews/mod.rs"]
mod publication_reviews;
#[path = "../publication_watchlists/mod.rs"]
mod publication_watchlists;
#[path = "../publications/mod.rs"]
mod publications;
#[path = "../publications_import.rs"]
mod publications_import;
#[path = "../sealed_cases.rs"]
mod sealed_cases;
#[path = "../sealed_publications.rs"]
mod sealed_publications;
#[path = "../stagnation_alerts/mod.rs"]
mod stagnation_alerts;
#[path = "../stagnation_job/mod.rs"]
mod stagnation_job;
#[path = "../stall_periods.rs"]
mod stall_periods;
#[path = "../strict_secrecy/mod.rs"]
mod strict_secrecy;
#[path = "../tjsp_calendar_import.rs"]
mod tjsp_calendar_import;
#[path = "../tribunal_freshness.rs"]
mod tribunal_freshness;
