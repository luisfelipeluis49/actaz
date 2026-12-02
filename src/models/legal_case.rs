use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};

#[model]
pub struct LegalCase {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: Option<i64>,
    pub responsible_user_id: Option<i64>,
    pub case_number: Option<String>,
    pub title: String,
    pub practice_area: Option<String>,
    pub court: Option<String>,
    #[default]
    pub is_sealed: bool,
    pub status: String,
    pub contracted_fee_cents: Option<i64>,
    #[default]
    pub currency: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct LegalCasePolicy;

#[policy]
impl LegalCasePolicy {
    pub async fn view(user: &User, legal_case: &LegalCase) -> bool {
        FirmUser::active_in_firm(user.id, legal_case.firm_id)
            .await
            .map(|m| m.is_some())
            .unwrap_or(false)
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "law.cases.manage")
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
            status: "open",
        })
    }
}
