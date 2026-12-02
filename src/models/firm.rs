use laravel::auth::policy;
use laravel::db;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::User;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, db::Json)]
pub struct FaqItem {
    pub question: String,
    pub answer: String,
}

#[model]
pub struct Firm {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub domain: Option<String>,
    pub oab_registration: Option<String>,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub whatsapp_number: Option<String>,
    #[default]
    pub faq_items: serde_json::Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct FirmPolicy;

#[policy]
impl FirmPolicy {
    pub fn view(_user: &User, _firm: &Firm) -> bool {
        true
    }
}

#[factory(Firm)]
pub struct FirmFactory;

impl FirmFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Firm> {
        let slug = format!("firm-{}", fake.unique().number::<u32>(1..=999_999));
        create!(Firm {
            name: fake.company(),
            slug: slug,
        })
    }
}
