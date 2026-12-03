use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil::Date};

use crate::models::{FirmUser, User};

/// A tribunal in DJEN's list and the date it last sent a batch (#90). Global reference data (ADR 0016): firms only
/// read it, the freshness job writes it.
#[model]
pub struct DjenTribunal {
    pub id: i64,
    /// DJEN's `sigla`, e.g. `TJSP`, `TRE-SP`.
    pub acronym: String,
    pub name: String,
    pub state: Option<String>,
    /// `dataUltimoEnvio`.
    pub last_sent_on: Option<Date>,
    pub checked_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct DjenTribunalPolicy;

#[policy]
impl DjenTribunalPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "law.publications.view")
            .await
            .unwrap_or(false)
    }
}
