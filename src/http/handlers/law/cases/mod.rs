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

use crate::http::handlers::law::confidentiality::{self, Confidentiality};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::confidentiality::level_rank;
use crate::models::contact::contact_names;
use crate::models::follow_up::CANCEL_CASE_OPENED;
use crate::models::legal_case::{
    CASE_TYPE_EXTRAJUDICIAL, CASE_TYPE_JUDICIAL, CLIENT_POLOS, CaseText, search_condition,
};
use crate::models::opportunity::{OpportunityPolicy, find_opportunity};
use crate::models::sealed_case_view::{SURFACE_CASE_EDIT, SURFACE_DOSSIER};
use crate::models::{
    ActivityLog, ConfidentialAccessLog, Contact, Deadline, FirmSecurityPolicy, FirmUser, LEVEL_CONFIDENCIAL,
    LEVEL_NORMAL, LEVEL_SIGILOSO, LegalCase, LegalCasePolicy, SealedCaseView, Task, User, record_activity,
};
use crate::services::crm_conflicts;
use crate::services::crm_funnel::lock_funnel;
use crate::services::follow_ups::{self, Scope};
use crate::support::cnj::{CnjError, CnjNumber};
use crate::support::money::{Money, parse_brl_cents};
use crate::support::practice_areas::{PRACTICE_AREAS, is_practice_area};

const PER_PAGE: u64 = 20;
const SUBJECT_TYPE: &str = "LegalCase";
const ACTIVITY_LIMIT: u64 = 100;

mod attributes;
mod helpers;
mod input;
mod read;
mod views;
mod write;
use attributes::*;
use helpers::*;
pub use input::*;
pub use read::*;
use views::*;
pub use write::*;
