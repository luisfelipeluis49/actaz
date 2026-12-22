use laravel::auth::Authenticated;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use serde_json::json;

use super::{TIMEZONE, ensure_linkable_case, ensure_member, field_error};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::task::can_view_linked_case;
use crate::models::{Appointment, AppointmentPolicy, User, record_activity};

/// Format sent by `<input type="datetime-local">`: a São Paulo wall-clock time without offset.
const LOCAL_DATETIME: &str = "%Y-%m-%dT%H:%M";

#[laravel::input]
#[validate(authenticated)]
pub struct AppointmentForm {
    #[validate(
        required.message("Informe o título do compromisso."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
    #[validate(
        required.message("Selecione uma área válida."),
        one_of("crm", "law", "adm").message("Selecione uma área válida.")
    )]
    pub area: String,
    #[validate(
        required.message("Informe o início."),
        date_format("%Y-%m-%dT%H:%M").message("Informe data e hora válidas.")
    )]
    pub starts_at: String,
    #[validate(
        required.message("Informe o término."),
        date_format("%Y-%m-%dT%H:%M").message("Informe data e hora válidas.")
    )]
    pub ends_at: String,
    #[serde(default)]
    pub all_day: bool,
    #[validate(max_length(500).message("Use no máximo :max caracteres."))]
    pub location: Option<String>,
    pub responsible_user_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    #[validate(max_length(5000).message("Use no máximo :max caracteres."))]
    pub notes: Option<String>,
}

impl AppointmentForm {
    /// Start and end as UTC instants. All-day appointments cover their local days from 00:00 to 23:59.
    fn period(&self) -> laravel::Result<(Timestamp, Timestamp)> {
        let starts = parse_local(&self.starts_at, "starts_at")?;
        let ends = parse_local(&self.ends_at, "ends_at")?;

        let (starts, ends) = if self.all_day {
            (starts.date().at(0, 0, 0, 0), ends.date().at(23, 59, 0, 0))
        } else {
            (starts, ends)
        };

        if ends <= starts {
            return Err(field_error("ends_at", "O término deve ser depois do início."));
        }

        Ok((starts.in_tz(TIMEZONE)?.timestamp(), ends.in_tz(TIMEZONE)?.timestamp()))
    }
}

/// Audit entry for a saved appointment; it records the scheduling fields, not the notes.
async fn log_appointment(
    firm_id: i64,
    user_id: i64,
    action: &'static str,
    appointment: &Appointment,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user_id),
        action,
        Some("Appointment"),
        Some(appointment.id),
        json!({
            "area": appointment.area,
            "starts_at": appointment.starts_at,
            "ends_at": appointment.ends_at,
            "responsible_user_id": appointment.responsible_user_id,
            "legal_case_id": appointment.legal_case_id,
        }),
    )
    .await?;
    Ok(())
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<AppointmentForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    create_for(&user, ctx.firm.id, form).await?;

    Ok(Redirect::back().with("status", "Compromisso criado."))
}

/// Every rule a new appointment must pass, beyond the form's own field rules; returns its period in UTC. The assistant
/// asks it before proposing one (#393), so nobody approves an appointment that would then be refused.
pub async fn check_new(user: &User, firm_id: i64, form: &AppointmentForm) -> laravel::Result<(Timestamp, Timestamp)> {
    user.authorize(AppointmentPolicy::create, firm_id).await?;
    let period = form.period()?;
    ensure_member(firm_id, form.responsible_user_id, "responsible_user_id").await?;
    ensure_linkable_case(user, firm_id, form.legal_case_id).await?;
    Ok(period)
}

/// Checks and creates an appointment as `user`, with its audit entry.
pub async fn create_for(user: &User, firm_id: i64, form: AppointmentForm) -> laravel::Result<Appointment> {
    let (starts_at, ends_at) = check_new(user, firm_id, &form).await?;
    let appointment = create!(Appointment {
        firm_id,
        legal_case_id: form.legal_case_id,
        responsible_user_id: form.responsible_user_id,
        created_by_id: Some(user.id),
        area: form.area,
        title: form.title,
        starts_at,
        ends_at,
        all_day: form.all_day,
        location: form.location,
        notes: form.notes,
    })
    .await?;

    log_appointment(firm_id, user.id, "appointment.created", &appointment).await?;
    Ok(appointment)
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(appointment_id): Params<i64>,
    Valid(form): Valid<AppointmentForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut appointment = find_for_user(&user, ctx.firm.id, appointment_id).await?;
    user.authorize(AppointmentPolicy::update, &appointment).await?;
    let (starts_at, ends_at) = form.period()?;
    ensure_member(ctx.firm.id, form.responsible_user_id, "responsible_user_id").await?;
    ensure_linkable_case(&user, ctx.firm.id, form.legal_case_id).await?;

    update!(appointment {
        legal_case_id: form.legal_case_id,
        responsible_user_id: form.responsible_user_id,
        area: form.area,
        title: form.title,
        starts_at: starts_at,
        ends_at: ends_at,
        all_day: form.all_day,
        location: form.location,
        notes: form.notes,
    })
    .await?;

    log_appointment(ctx.firm.id, user.id, "appointment.updated", &appointment).await?;

    Ok(Redirect::back().with("status", "Compromisso atualizado."))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(appointment_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let appointment = find_for_user(&user, ctx.firm.id, appointment_id).await?;
    user.authorize(AppointmentPolicy::delete, &appointment).await?;

    let (id, title, starts_at) = (appointment.id, appointment.title.clone(), appointment.starts_at);
    appointment.delete().await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "appointment.deleted",
        Some("Appointment"),
        Some(id),
        json!({ "title": title, "starts_at": starts_at }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Compromisso excluído."))
}

/// The firm's appointment, or `404` when it belongs to another firm or is linked to a case the user may not view.
async fn find_for_user(user: &User, firm_id: i64, appointment_id: i64) -> laravel::Result<Appointment> {
    let Some(appointment) = Appointment::query()
        .filter(Appointment::id.eq(appointment_id) & Appointment::firm_id.eq(firm_id))
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    if !can_view_linked_case(user.id, firm_id, appointment.legal_case_id).await {
        return Err(laravel::abort(404));
    }

    Ok(appointment)
}

fn parse_local(value: &str, field: &str) -> laravel::Result<civil::DateTime> {
    civil::DateTime::strptime(LOCAL_DATETIME, value).map_err(|_| field_error(field, "Informe data e hora válidas."))
}
