//! Create, edit and delete hearings (#30). Spec: `docs/domain/hearings.md`.

use laravel::auth::Authenticated;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::ValidatesRequest;
use serde_json::json;

use super::court_events::{
    ensure_responsible, field_error, find_visible_case, linkable_case, may_manage, parse_local_instant,
};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{Hearing, HearingPolicy, User, record_activity};

const SUBJECT_TYPE: &str = "Hearing";

#[laravel::input]
pub struct HearingForm {
    #[validate(required.message("Selecione o processo."))]
    pub legal_case_id: i64,
    #[validate(
        required.message("Selecione o tipo de audiência."),
        one_of(["conciliation", "instruction", "oral_argument", "other"]).message("Selecione um tipo de audiência válido.")
    )]
    pub hearing_type: String,
    #[validate(
        required.message("Informe a data e a hora de início."),
        date_format("%Y-%m-%dT%H:%M").message("Informe data e hora válidas.")
    )]
    pub starts_at: String,
    #[validate(date_format("%Y-%m-%dT%H:%M").message("Informe data e hora válidas."))]
    pub ends_at: Option<String>,
    #[validate(
        required.message("Selecione a modalidade."),
        one_of(["in_person", "virtual", "hybrid"]).message("Selecione uma modalidade válida.")
    )]
    pub mode: String,
    #[validate(max_length(500).message("Use no máximo :max caracteres."))]
    pub location: Option<String>,
    #[validate(
        url.message("Informe um link válido, começando com http:// ou https://."),
        max_length(500).message("Use no máximo :max caracteres.")
    )]
    pub link: Option<String>,
    #[validate(
        required.message("Selecione a situação."),
        one_of(["scheduled", "held", "postponed", "cancelled"]).message("Selecione uma situação válida.")
    )]
    pub status: String,
    pub responsible_user_id: Option<i64>,
    #[validate(max_length(10000).message("Use no máximo :max caracteres."))]
    pub outcome_notes: Option<String>,
}

impl ValidatesRequest for HearingForm {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        may_manage(request).await
    }
}

impl HearingForm {
    /// Start and optional end as UTC instants; the end, when given, must come after the start.
    fn period(&self) -> laravel::Result<(Timestamp, Option<Timestamp>)> {
        let starts = parse_local_instant(&self.starts_at, "starts_at")?;
        let ends = self
            .ends_at
            .as_deref()
            .map(|value| parse_local_instant(value, "ends_at"))
            .transpose()?;

        if ends.is_some_and(|ends| ends <= starts) {
            return Err(field_error("ends_at", "O término deve ser depois do início."));
        }
        Ok((starts, ends))
    }

    /// In person needs a place, virtual needs a link, hybrid needs at least one of them.
    fn check_mode(&self) -> laravel::Result<()> {
        match self.mode.as_str() {
            "in_person" if self.location.is_none() => {
                Err(field_error("location", "Informe o local da audiência presencial."))
            }
            "virtual" if self.link.is_none() => Err(field_error("link", "Informe o link da audiência virtual.")),
            "hybrid" if self.location.is_none() && self.link.is_none() => Err(field_error(
                "location",
                "Informe o local, o link ou ambos para a audiência híbrida.",
            )),
            _ => Ok(()),
        }
    }
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<HearingForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(HearingPolicy::create, ctx.firm.id).await?;
    let legal_case = linkable_case(&user, ctx.firm.id, form.legal_case_id).await?;
    let (starts_at, ends_at) = form.period()?;
    form.check_mode()?;
    ensure_responsible(&legal_case, form.responsible_user_id, None).await?;

    let hearing = create!(Hearing {
        firm_id: ctx.firm.id,
        legal_case_id: legal_case.id,
        responsible_user_id: form.responsible_user_id,
        created_by_id: Some(user.id),
        hearing_type: form.hearing_type,
        starts_at,
        ends_at,
        mode: form.mode,
        location: form.location,
        link: form.link,
        status: form.status,
        outcome_notes: form.outcome_notes,
    })
    .await?;

    record_created(&ctx, &user, &hearing).await?;
    crate::services::webhooks_outbound::enqueue_event(
        ctx.firm.id,
        crate::services::webhooks_outbound::EVENT_HEARING_SCHEDULED,
        "hearing",
        hearing.id,
        legal_case.is_sealed,
    )
    .await?;

    Ok(Redirect::back().with("status", "Audiência cadastrada."))
}

async fn record_created(ctx: &FirmContext, user: &User, hearing: &Hearing) -> laravel::Result<()> {
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "hearing.created",
        Some(SUBJECT_TYPE),
        Some(hearing.id),
        json!({
            "legal_case_id": hearing.legal_case_id,
            "hearing_type": hearing.hearing_type,
            "mode": hearing.mode,
            "status": hearing.status,
            "starts_at": hearing.starts_at,
        }),
    )
    .await?;
    Ok(())
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(hearing_id): Params<i64>,
    Valid(form): Valid<HearingForm>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut hearing = find_for_user(&user, ctx.firm.id, hearing_id).await?;
    user.authorize(HearingPolicy::update, &hearing).await?;
    let legal_case = linkable_case(&user, ctx.firm.id, form.legal_case_id).await?;
    let (starts_at, ends_at) = form.period()?;
    form.check_mode()?;
    let same_case = hearing.legal_case_id == legal_case.id;
    let current = hearing.responsible_user_id.filter(|_| same_case);
    ensure_responsible(&legal_case, form.responsible_user_id, current).await?;

    let before = hearing.clone();
    update!(hearing {
        legal_case_id: legal_case.id,
        responsible_user_id: form.responsible_user_id,
        hearing_type: form.hearing_type,
        starts_at: starts_at,
        ends_at: ends_at,
        mode: form.mode,
        location: form.location,
        link: form.link,
        status: form.status,
        outcome_notes: form.outcome_notes,
    })
    .await?;

    log_changes(&ctx, &user, &before, &hearing).await?;

    Ok(Redirect::back().with("status", "Audiência atualizada."))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(hearing_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let hearing = find_for_user(&user, ctx.firm.id, hearing_id).await?;
    user.authorize(HearingPolicy::delete, &hearing).await?;

    let (id, legal_case_id, starts_at) = (hearing.id, hearing.legal_case_id, hearing.starts_at);
    hearing.delete().await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "hearing.deleted",
        Some(SUBJECT_TYPE),
        Some(id),
        json!({ "legal_case_id": legal_case_id, "starts_at": starts_at }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Audiência excluída."))
}

/// The firm's hearing, or `404` when it belongs to another firm or to a case the user may not see.
pub async fn find_for_user(user: &User, firm_id: i64, hearing_id: i64) -> laravel::Result<Hearing> {
    let hearing = Hearing::query()
        .filter(Hearing::id.eq(hearing_id) & Hearing::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    find_visible_case(user, firm_id, hearing.legal_case_id).await?;
    Ok(hearing)
}

fn changed_fields(before: &Hearing, after: &Hearing) -> Vec<&'static str> {
    let checks = [
        ("legal_case_id", before.legal_case_id != after.legal_case_id),
        ("hearing_type", before.hearing_type != after.hearing_type),
        ("starts_at", before.starts_at != after.starts_at),
        ("ends_at", before.ends_at != after.ends_at),
        ("mode", before.mode != after.mode),
        ("location", before.location != after.location),
        ("link", before.link != after.link),
        ("status", before.status != after.status),
        (
            "responsible_user_id",
            before.responsible_user_id != after.responsible_user_id,
        ),
        ("outcome_notes", before.outcome_notes != after.outcome_notes),
    ];
    checks
        .into_iter()
        .filter(|(_, differs)| *differs)
        .map(|(name, _)| name)
        .collect()
}

/// Logs `hearing.updated` with the changed field names and, separately, `hearing.status_changed`.
async fn log_changes(ctx: &FirmContext, user: &User, before: &Hearing, after: &Hearing) -> laravel::Result<()> {
    let fields = changed_fields(before, after);
    if !fields.is_empty() {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "hearing.updated",
            Some(SUBJECT_TYPE),
            Some(after.id),
            json!({ "legal_case_id": after.legal_case_id, "fields": fields }),
        )
        .await?;
    }
    if before.status != after.status {
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "hearing.status_changed",
            Some(SUBJECT_TYPE),
            Some(after.id),
            json!({ "legal_case_id": after.legal_case_id, "from": before.status, "to": after.status }),
        )
        .await?;
    }
    Ok(())
}
