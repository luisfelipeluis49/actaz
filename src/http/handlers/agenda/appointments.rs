use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::task::can_view_linked_case;
use crate::models::{Appointment, AppointmentPolicy, User, record_activity};
use crate::services::agenda::appointments::{AppointmentForm, create_for, log_appointment};
use crate::services::agenda::{ensure_linkable_case, ensure_member};

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<AppointmentForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    create_for(&user, ctx.firm.id, form).await?;

    Ok(Redirect::back().with("status", "Compromisso criado."))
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
