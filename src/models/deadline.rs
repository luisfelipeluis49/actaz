use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Dates, Timestamp, ToSpan, civil};

use crate::models::{FirmUser, User};

#[model]
pub struct Deadline {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub assignee_id: Option<i64>,
    pub kind: String,
    pub title: String,
    pub availability_date: Option<civil::Date>,
    pub publication_date: Option<civil::Date>,
    pub soft_deadline: civil::Date,
    pub fatal_deadline: civil::Date,
    pub completed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct DeadlinePolicy;

#[policy]
impl DeadlinePolicy {
    pub async fn view(user: &User, deadline: &Deadline) -> bool {
        FirmUser::active_in_firm(user.id, deadline.firm_id)
            .await
            .map(|m| m.is_some())
            .unwrap_or(false)
    }
}

#[factory(Deadline)]
pub struct DeadlineFactory;

impl DeadlineFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Deadline> {
        let today = laravel::time::today();
        create!(Deadline {
            firm_id: 1,
            legal_case_id: 1,
            kind: "procedural",
            title: format!("Prazo {}", fake.word()),
            soft_deadline: today.plus(5.days()),
            fatal_deadline: today.plus(10.days()),
        })
    }
}
