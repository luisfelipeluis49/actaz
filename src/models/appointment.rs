use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Dates, Timestamp, ToSpan};

use crate::models::User;
use crate::models::task::{AGENDA_MANAGE_PERMISSION, AGENDA_VIEW_PERMISSION, can_view_linked_case, has_permission};

/// A calendar commitment (meeting, call, visit) on the shared agenda. Stored in UTC.
#[model]
pub struct Appointment {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: Option<i64>,
    pub responsible_user_id: Option<i64>,
    pub created_by_id: Option<i64>,
    pub area: String,
    pub title: String,
    pub starts_at: Timestamp,
    pub ends_at: Timestamp,
    #[default]
    pub all_day: bool,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct AppointmentPolicy;

#[policy]
impl AppointmentPolicy {
    pub async fn view(user: &User, appointment: &Appointment) -> bool {
        has_permission(user.id, appointment.firm_id, AGENDA_VIEW_PERMISSION).await
            && can_view_linked_case(user.id, appointment.firm_id, appointment.legal_case_id).await
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, AGENDA_MANAGE_PERMISSION).await
    }

    pub async fn update(user: &User, appointment: &Appointment) -> bool {
        has_permission(user.id, appointment.firm_id, AGENDA_MANAGE_PERMISSION).await
            && can_view_linked_case(user.id, appointment.firm_id, appointment.legal_case_id).await
    }

    pub async fn delete(user: &User, appointment: &Appointment) -> bool {
        has_permission(user.id, appointment.firm_id, AGENDA_MANAGE_PERMISSION).await
            && can_view_linked_case(user.id, appointment.firm_id, appointment.legal_case_id).await
    }
}

#[factory(Appointment)]
pub struct AppointmentFactory;

impl AppointmentFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Appointment> {
        let starts_at = laravel::now().plus(1.day());
        create!(Appointment {
            firm_id: 1,
            area: "law",
            title: format!("Reunião {}", fake.word()),
            starts_at: starts_at.timestamp(),
            ends_at: starts_at.plus(1.hour()).timestamp(),
        })
    }
}
