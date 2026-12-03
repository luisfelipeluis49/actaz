use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Dates, Timestamp, ToSpan};

use crate::models::User;
use crate::models::task::has_permission;

pub const CASES_VIEW_PERMISSION: &str = "law.cases.view";
pub const CASES_MANAGE_PERMISSION: &str = "law.cases.manage";

/// `conciliation` is the conciliação/mediação hearing of Art. 334 CPC; `instruction` the audiência de instrução e
/// julgamento (Arts. 358 ff. CPC); `oral_argument` a sustentação oral before a court (Art. 937 CPC).
pub const HEARING_TYPES: [&str; 4] = ["conciliation", "instruction", "oral_argument", "other"];
pub const HEARING_MODES: [&str; 3] = ["in_person", "virtual", "hybrid"];
pub const HEARING_STATUSES: [&str; 4] = ["scheduled", "held", "postponed", "cancelled"];

/// A hearing (audiência) of a case. Stored in UTC, shown in America/Sao_Paulo. See `docs/domain/hearings.md`.
#[model]
pub struct Hearing {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub responsible_user_id: Option<i64>,
    pub created_by_id: Option<i64>,
    /// One of [`HEARING_TYPES`].
    pub hearing_type: String,
    pub starts_at: Timestamp,
    pub ends_at: Option<Timestamp>,
    /// One of [`HEARING_MODES`].
    pub mode: String,
    pub location: Option<String>,
    pub link: Option<String>,
    /// One of [`HEARING_STATUSES`].
    #[default]
    pub status: String,
    pub outcome_notes: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// pt-BR label of a hearing type, used where the server builds a title (the agenda).
pub fn hearing_type_label(hearing_type: &str) -> &'static str {
    match hearing_type {
        "conciliation" => "Audiência de conciliação/mediação",
        "instruction" => "Audiência de instrução e julgamento",
        "oral_argument" => "Sustentação oral",
        _ => "Audiência",
    }
}

pub struct HearingPolicy;

#[policy]
impl HearingPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, CASES_VIEW_PERMISSION).await
    }

    pub async fn view(user: &User, hearing: &Hearing) -> bool {
        has_permission(user.id, hearing.firm_id, CASES_VIEW_PERMISSION).await
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, CASES_MANAGE_PERMISSION).await
    }

    pub async fn update(user: &User, hearing: &Hearing) -> bool {
        has_permission(user.id, hearing.firm_id, CASES_MANAGE_PERMISSION).await
    }

    pub async fn delete(user: &User, hearing: &Hearing) -> bool {
        has_permission(user.id, hearing.firm_id, CASES_MANAGE_PERMISSION).await
    }
}

#[factory(Hearing)]
pub struct HearingFactory;

impl HearingFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Hearing> {
        let starts_at = laravel::now().plus(7.days());
        create!(Hearing {
            firm_id: 1,
            legal_case_id: 1,
            hearing_type: "conciliation",
            starts_at: starts_at.timestamp(),
            mode: "virtual",
            link: Some("https://videoconferencia.example.jus.br/sala/1".to_string()),
        })
    }
}
