//! Case registry and dossier (Jurídico, #23). Behaviour spec: `docs/domain/cases.md`.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, Props, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use laravel::validation::{Field, InvalidInput, RuleError, ValidatesRequest, ValidationRule};
use serde::Serialize;
use serde_json::json;

use crate::http::handlers::erp::portal_releases::case_releases;
use crate::http::handlers::law::case_access;
use crate::http::handlers::law::case_members::{NOBODY_LEFT, log_added};
use crate::http::handlers::law::confidentiality::{self, Confidentiality};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::confidentiality::level_rank;
use crate::models::contact::{contact_names, find_contact};
use crate::models::follow_up::CANCEL_CASE_OPENED;
use crate::models::legal_case::{
    CASE_TYPE_EXTRAJUDICIAL, CASE_TYPE_JUDICIAL, CLIENT_POLOS, CaseText, search_condition,
};
use crate::models::opportunity::{OpportunityPolicy, find_opportunity};
use crate::models::sealed_case_view::{SURFACE_CASE_EDIT, SURFACE_DOSSIER};
use crate::models::{
    ActivityLog, CaseMember, ConfidentialAccessLog, Contact, ContactPolicy, Deadline, DocumentTemplatePolicy,
    FirmSecurityPolicy, FirmUser, LEVEL_CONFIDENCIAL, LEVEL_NORMAL, LEVEL_SIGILOSO, LegalCase, LegalCasePolicy,
    SealedCaseView, Task, User, VIEW_CASES_PERMISSION, record_activity,
};
use crate::services::crm_conflicts;
use crate::services::crm_funnel::lock_funnel;
use crate::services::follow_ups::{self, Scope};
use crate::services::retention;
use crate::support::cnj::{CnjError, CnjNumber};
use crate::support::lenient_encrypted::{LenientEncrypted, is_placeholder};
use crate::support::money::{Money, parse_brl_cents};
use crate::support::practice_areas::{PRACTICE_AREAS, is_practice_area};

const PER_PAGE: u64 = 20;
const SUBJECT_TYPE: &str = "LegalCase";
const ACTIVITY_LIMIT: u64 = 100;

mod attributes;
mod calendar_place;
mod helpers;
mod input;
mod level;
mod missing_closing_dates;
mod read;
mod same_number;
mod stale;
mod views;
mod write;
use attributes::*;
pub use calendar_place::{CalendarPlaceInput, update_calendar_place};
use helpers::*;
pub use input::*;
pub use level::{UpdateCaseConfidentialityInput, update_confidentiality};
use missing_closing_dates::count_missing_closing_dates;
pub use missing_closing_dates::{ClosingDateInput, missing_closing_dates, set_closing_date};
pub use read::*;
pub use same_number::{SameNumberInput, same_number};
use views::*;
pub use write::*;
