use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, civil};

use crate::models::{FirmUser, User};

/// A judicial or extrajudicial matter (processo). See `docs/domain/cases.md`.
#[model]
pub struct LegalCase {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: Option<i64>,
    pub responsible_user_id: Option<i64>,
    /// CNJ unique number, stored masked (`NNNNNNN-DD.AAAA.J.TR.OOOO`, Res. CNJ 65/2008).
    pub case_number: Option<String>,
    pub title: String,
    pub practice_area: Option<String>,
    pub court: Option<String>,
    // TODO(#28): sealed-case behaviour (Art. 189 CPC); kept `false` and out of the registry forms.
    #[default]
    pub is_sealed: bool,
    /// One of [`CASE_STATUSES`]. Kept as text so other modules' factories stay source compatible.
    pub status: String,
    pub contracted_fee_cents: Option<i64>,
    #[default]
    pub currency: String,
    /// One of [`CASE_TYPES`].
    #[default]
    pub case_type: String,
    pub court_unit: Option<String>,
    pub district: Option<String>,
    pub state: Option<String>,
    pub instance: Option<String>,
    pub phase: Option<String>,
    pub subject: Option<String>,
    pub opposing_party: Option<String>,
    pub cause_value_cents: Option<i64>,
    pub opened_on: Option<civil::Date>,
    pub closed_on: Option<civil::Date>,
    pub description: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub const CASE_TYPE_JUDICIAL: &str = "judicial";
pub const CASE_TYPE_EXTRAJUDICIAL: &str = "extrajudicial";
pub const CASE_TYPES: &[&str] = &[CASE_TYPE_JUDICIAL, CASE_TYPE_EXTRAJUDICIAL];

/// No hard delete: a case leaves the active list by moving to `closed` or `archived`.
pub const CASE_STATUSES: &[&str] = &["active", "suspended", "closed", "archived"];

/// Instância: first instance, second instance (tribunais locais/regionais), superior courts.
pub const CASE_INSTANCES: &[&str] = &["first", "second", "superior"];

/// Fase processual.
pub const CASE_PHASES: &[&str] = &["knowledge", "appeal", "enforcement", "closed"];

/// Federative units (UF).
pub const BRAZILIAN_STATES: &[&str] = &[
    "AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI", "RJ",
    "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO",
];

impl LegalCase {
    pub fn is_judicial(&self) -> bool {
        self.case_type == CASE_TYPE_JUDICIAL
    }
}

pub struct LegalCasePolicy;

#[policy]
impl LegalCasePolicy {
    /// Listing a firm's cases needs `law.cases.view` (which implies an active membership).
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.cases.view").await
    }

    pub async fn view(user: &User, legal_case: &LegalCase) -> bool {
        Self::has(user, legal_case.firm_id, "law.cases.view").await
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, "law.cases.manage").await
    }

    pub async fn update(user: &User, legal_case: &LegalCase) -> bool {
        Self::has(user, legal_case.firm_id, "law.cases.manage").await
    }
}

impl LegalCasePolicy {
    async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, permission)
            .await
            .unwrap_or(false)
    }
}

#[factory(LegalCase)]
pub struct LegalCaseFactory;

impl LegalCaseFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<LegalCase> {
        create!(LegalCase {
            firm_id: 1,
            title: format!("Ação {}", fake.word()),
            status: "active",
        })
    }

    pub fn extrajudicial(self) -> Self {
        self.state(|legal_case, _| {
            legal_case
                .case_type(CASE_TYPE_EXTRAJUDICIAL)
                .subject("Consultoria contratual")
        })
    }
}
