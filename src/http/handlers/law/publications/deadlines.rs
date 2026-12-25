//! Creating a deadline from a publication, through the #24 engine (`create_deadline_for_case`).
//!
//! The court is the one of the case number; the lawyer may add its comarca or unit (#430).
//!
//! The trigger is the publication's availability date (`TriggerKind::Availability`): the engine derives the
//! publication date and the start day (CPC Art. 224 §§2º-3º; Lei 11.419/2006 Art. 4º §§3º-4º). The user confirms
//! the length and the other fields; ActaZ never creates a fatal date on its own.

use laravel::auth::Authenticated;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use super::{find_visible_case, find_visible_publication};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::court::{UnitChoices, choose_unit, unit_choices, unit_named};
use crate::models::deadline::{NewDeadline, court_for};
use crate::models::publication::STATUS_PROCESSED;
use crate::models::{
    DeadlinePolicy, LegalCase, Publication, PublicationDeadline, PublicationPolicy, User, record_activity,
};
use crate::services::deadline_creation::create_assigned;
use crate::services::publications::import::SUBJECT_TYPE;
use crate::services::publications::inbox::show_path;
use crate::support::deadlines::{CourtRef, DeadlineKind, DeadlineRequest, DoubledReason, LengthUnit, TriggerKind};

#[laravel::input]
#[validate(authenticated)]
pub struct PublicationDeadlineInput {
    #[validate(
        required.message("Informe o título do prazo."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
    #[validate(required.message("Selecione o tipo de prazo."))]
    pub kind: DeadlineKind,
    #[validate(
        required.message("Informe a duração do prazo."),
        min_value(1).message("A duração deve ser de pelo menos 1."),
        max_value(3650).message("A duração deve ser de no máximo 3650.")
    )]
    pub length: u32,
    #[validate(required.message("Selecione a unidade."))]
    pub unit: LengthUnit,
    pub doubled_reason: Option<DoubledReason>,
    /// The comarca or unit of the case's court (`J.TR/unit`, #430). Empty means none.
    #[validate(max_length(40).message("Use no máximo :max caracteres."))]
    pub court_ref: Option<String>,
    pub assignee_id: Option<i64>,
    #[serde(default)]
    pub add_to_team: bool,
    #[validate(
        required.message("Informe a antecedência do prazo interno."),
        min_value(0).message("A antecedência não pode ser negativa."),
        max_value(30).message("A antecedência deve ser de no máximo 30 dias úteis.")
    )]
    pub soft_offset_days: u32,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<PublicationDeadlineInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut publication = find_visible_publication(&user, ctx.firm.id, id).await?;
    user.authorize(PublicationPolicy::manage, &publication).await?;
    user.authorize(DeadlinePolicy::create, ctx.firm.id).await?;

    let case_id = linkable_case_id(&publication)?;
    let legal_case = find_visible_case(user.id, ctx.firm.id, case_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let request = deadline_request(&input, &publication, &legal_case).await?;
    let new_deadline = NewDeadline {
        title: input.title,
        assignee_id: input.assignee_id,
        request,
    };
    let deadline = create_assigned(&legal_case, &user, new_deadline, input.add_to_team).await?;

    link_publication(ctx.firm.id, user.id, &mut publication, deadline.id).await?;

    let details = json!({ "deadline_id": deadline.id, "legal_case_id": legal_case.id });
    let (firm_id, user_id) = (Some(ctx.firm.id), Some(user.id));
    record_activity(
        firm_id,
        user_id,
        "publication.deadline_created",
        Some(SUBJECT_TYPE),
        Some(publication.id),
        details,
    )
    .await?;

    Ok(Redirect::to(show_path(publication.id)).with("status", "Prazo cadastrado a partir da publicação."))
}

async fn link_publication(
    firm_id: i64,
    user_id: i64,
    publication: &mut Publication,
    deadline_id: i64,
) -> laravel::Result<()> {
    create!(PublicationDeadline {
        firm_id: firm_id,
        publication_id: publication.id,
        deadline_id: deadline_id,
        created_by_id: Some(user_id),
    })
    .await?;
    update!(publication {
        status: STATUS_PROCESSED
    })
    .await?;
    Ok(())
}

/// The case a cancelled or unlinked publication cannot give a deadline for.
fn linkable_case_id(publication: &Publication) -> laravel::Result<i64> {
    if publication.is_cancelled() {
        return Err(invalid(
            "title",
            "A publicação foi cancelada na fonte; não é possível gerar prazo a partir dela.",
        ));
    }
    publication.legal_case_id.ok_or_else(|| {
        invalid(
            "legal_case_id",
            "Vincule a publicação a um processo antes de gerar o prazo.",
        )
    })
}

async fn deadline_request(
    input: &PublicationDeadlineInput,
    publication: &Publication,
    legal_case: &LegalCase,
) -> laravel::Result<DeadlineRequest> {
    let court = chosen_court(publication, legal_case, input.court_ref.as_deref()).await?;
    Ok(DeadlineRequest {
        kind: input.kind,
        trigger_kind: TriggerKind::Availability,
        trigger_date: publication.availability_date,
        length: input.length,
        unit: input.unit,
        doubled_reason: input.doubled_reason,
        // Publications create procedural deadlines in practice; a substantive one defaults to judicial (#98).
        substantive_nature: None,
        court,
        soft_offset_days: input.soft_offset_days,
        alternate_trigger: None,
    })
}

/// The court of the publication's case number, or of the linked case when the publication has none.
fn publication_court(publication: &Publication, legal_case: &LegalCase) -> laravel::Result<CourtRef> {
    court_for(publication.real_case_number().as_deref(), legal_case)
}

/// That court, with the unit the lawyer chose. A unit is never added by the server on its own (#430).
async fn chosen_court(
    publication: &Publication,
    legal_case: &LegalCase,
    chosen: Option<&str>,
) -> laravel::Result<CourtRef> {
    let court = publication_court(publication, legal_case)?;
    let Some(code) = chosen.map(str::trim).filter(|code| !code.is_empty()) else {
        return Ok(court);
    };
    choose_unit(&court, code).await?.ok_or_else(|| {
        invalid(
            "court_ref",
            "Escolha uma comarca ou unidade do tribunal deste processo.",
        )
    })
}

/// The unit filled in on the form, with the court organ it came from, so the lawyer can check it.
#[derive(Serialize)]
pub struct SuggestedUnit {
    pub code: String,
    pub organ: String,
}

#[derive(Default, Serialize)]
pub struct PublicationCourt {
    #[serde(flatten)]
    pub choices: UnitChoices,
    pub suggested: Option<SuggestedUnit>,
}

/// The court units of the "Gerar prazo" form, and the one the publication's organ names exactly (#430).
pub async fn court_choices(
    publication: &Publication,
    cases: &[LegalCase],
    can_create: bool,
) -> laravel::Result<PublicationCourt> {
    let linked = publication
        .legal_case_id
        .and_then(|id| cases.iter().find(|c| c.id == id));
    let Some(legal_case) = linked.filter(|_| can_create) else {
        return Ok(PublicationCourt::default());
    };
    // The page opens without the choice of a unit; the form refuses to count without a court.
    let Ok(court) = publication_court(publication, legal_case) else {
        return Ok(PublicationCourt::default());
    };
    let suggested = match publication.court_unit.as_deref() {
        Some(organ) => unit_named(&court, organ).await?.map(|code| SuggestedUnit {
            code,
            organ: organ.trim().to_string(),
        }),
        None => None,
    };
    Ok(PublicationCourt {
        choices: unit_choices(&court).await?,
        suggested,
    })
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
