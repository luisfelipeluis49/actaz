use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};

#[model]
pub struct Contact {
    pub id: i64,
    pub firm_id: i64,
    pub contact_type: String,
    pub status: String,
    pub source: String,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub lgpd_consent_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct ContactPolicy;

#[policy]
impl ContactPolicy {
    pub async fn view(user: &User, contact: &Contact) -> bool {
        FirmUser::active_in_firm(user.id, contact.firm_id)
            .await
            .map(|m| m.is_some())
            .unwrap_or(false)
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "crm.contacts.manage")
            .await
            .unwrap_or(false)
    }
}

#[factory(Contact)]
pub struct ContactFactory;

impl ContactFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Contact> {
        create!(Contact {
            firm_id: 1,
            contact_type: "lead",
            status: "new",
            source: "manual",
            name: fake.name(),
            email: Some(fake.unique().email()),
        })
    }
}
