//! Statutory stall periods of a case (#106): the fields the legal alerts read, edited from the case page, and the
//! dossier section that shows the dates and the open alerts. Spec: `docs/domain/stagnation-alerts.md` §9.

use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::time::civil;
use laravel::validation::{Field, RuleError, ValidationRule};
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::stagnation_alert::STATUS_OPEN;
use crate::models::{LegalCase, LegalCasePolicy, StagnationAlert, StagnationAlertPolicy, User, record_activity};
use crate::services::stagnation::{facts_of, sao_paulo_date};
use crate::services::stall_periods::{self, EnforcementDates, RegimeNote};

/// Logged when these fields change. Excluded from the movement definition (`services::stagnation`): recording a
/// milestone or a pending act is bookkeeping, not movement of the case, and must not reset the Art. 485 II count.
pub const UPDATED_ACTION: &str = "legal_case.stall_periods_updated";

#[laravel::input]
#[validate(authenticated)]
pub struct StallPeriodsInput {
    #[validate(
        one_of("execution", "sentence_enforcement", "tax_enforcement").message("Escolha um tipo de execução válido.")
    )]
    pub enforcement_kind: Option<String>,
    #[validate(date.message("Informe uma data válida."), NotInFutureRule)]
    pub unsuccessful_attempt_known_on: Option<civil::Date>,
    // Same bounds as `stall_periods::{MIN,MAX}_PRESCRIPTION_YEARS` (the macro needs literals).
    #[validate(
        min_value(1).message("O prazo de prescrição deve ser de pelo menos 1 ano."),
        max_value(20).message("O prazo de prescrição deve ser de no máximo 20 anos.")
    )]
    pub prescription_years: Option<i32>,
    #[validate(date.message("Informe uma data válida."), NotInFutureRule)]
    pub plaintiff_pending_since: Option<civil::Date>,
}

fn changed_fields(
    legal_case: &LegalCase,
    input: &StallPeriodsInput,
    milestone: Option<civil::Date>,
    years: Option<i32>,
) -> Vec<&'static str> {
    let checks = [
        (
            "enforcement_kind",
            legal_case.enforcement_kind != input.enforcement_kind,
        ),
        (
            "unsuccessful_attempt_known_on",
            legal_case.unsuccessful_attempt_known_on != milestone,
        ),
        ("prescription_years", legal_case.prescription_years != years),
        (
            "plaintiff_pending_since",
            legal_case.plaintiff_pending_since != input.plaintiff_pending_since,
        ),
    ];
    checks
        .into_iter()
        .filter(|(_, differs)| *differs)
        .map(|(name, _)| name)
        .collect()
}

async fn save(
    legal_case: &mut LegalCase,
    input: &StallPeriodsInput,
    milestone: Option<civil::Date>,
    years: Option<i32>,
) -> laravel::Result<()> {
    update!(legal_case {
        enforcement_kind: input.enforcement_kind.clone(),
        unsuccessful_attempt_known_on: milestone,
        prescription_years: years,
        plaintiff_pending_since: input.plaintiff_pending_since,
    })
    .await?;
    Ok(())
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<StallPeriodsInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    // The milestone and the prescription period only mean something for an enforcement.
    let enforcement = input.enforcement_kind.is_some();
    let milestone = input.unsuccessful_attempt_known_on.filter(|_| enforcement);
    let years = input.prescription_years.filter(|_| enforcement);

    let changed = changed_fields(&legal_case, &input, milestone, years);
    if changed.is_empty() {
        return Ok(Redirect::back());
    }

    save(&mut legal_case, &input, milestone, years).await?;

    // Field names only: dates of a sealed case are not text, but nothing here needs more than the names.
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        UPDATED_ACTION,
        Some("LegalCase"),
        Some(legal_case.id),
        json!({ "fields": changed }),
    )
    .await?;

    Ok(Redirect::back().with(
        "status",
        "Prazos legais de paralisação atualizados. Os alertas são revistos na próxima verificação diária.",
    ))
}

/// The case page's "Prazos legais de paralisação" section.
#[derive(Serialize)]
pub struct DossierSection {
    enforcement_kind: Option<String>,
    unsuccessful_attempt_known_on: Option<civil::Date>,
    prescription_years: Option<i32>,
    /// The years used: the lawyer's, or 5 for a tax enforcement.
    effective_prescription_years: Option<i32>,
    plaintiff_pending_since: Option<civil::Date>,
    dates: Option<EnforcementDates>,
    notes: Vec<&'static str>,
    alerts: Vec<AlertView>,
    can_manage: bool,
    today: civil::Date,
}

#[derive(Serialize)]
struct AlertView {
    id: i64,
    kind: String,
    stage: Option<String>,
    last_movement_on: civil::Date,
    days_without_movement: i32,
    legal_date: Option<civil::Date>,
}

/// Only for a case the user may see (the caller loaded it with `LegalCase::find_visible`).
pub async fn dossier_section(user: &User, legal_case: &LegalCase) -> laravel::Result<DossierSection> {
    let facts = facts_of(legal_case);
    let alerts = if StagnationAlertPolicy::view_any(user, legal_case.firm_id).await {
        StagnationAlert::query()
            .filter(
                StagnationAlert::firm_id.eq(legal_case.firm_id)
                    & StagnationAlert::legal_case_id.eq(legal_case.id)
                    & StagnationAlert::status.eq(STATUS_OPEN),
            )
            .order_by(StagnationAlert::id.asc())
            .get()
            .await?
            .into_iter()
            .map(|a| AlertView {
                id: a.id,
                kind: a.kind,
                stage: a.stage,
                last_movement_on: a.last_movement_on,
                days_without_movement: a.days_without_movement,
                legal_date: a.legal_date,
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(DossierSection {
        enforcement_kind: legal_case.enforcement_kind.clone(),
        unsuccessful_attempt_known_on: legal_case.unsuccessful_attempt_known_on,
        prescription_years: legal_case.prescription_years,
        effective_prescription_years: stall_periods::prescription_years(&facts),
        plaintiff_pending_since: legal_case.plaintiff_pending_since,
        dates: stall_periods::enforcement_dates(&facts),
        notes: stall_periods::regime_notes(&facts).into_iter().map(note_key).collect(),
        alerts,
        can_manage: LegalCasePolicy::update(user, legal_case).await,
        today: sao_paulo_date(laravel::now().timestamp())?,
    })
}

fn note_key(note: RegimeNote) -> &'static str {
    match note {
        RegimeNote::BeforeLei14195 => "before_lei_14195",
        RegimeNote::OpenedOnMissing => "opened_on_missing",
        RegimeNote::PrescriptionYearsMissing => "prescription_years_missing",
    }
}

/// A recorded milestone or pending act cannot be in the future (São Paulo date).
pub(super) struct NotInFutureRule;

impl ValidationRule for NotInFutureRule {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let Some(date) = field
            .value
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<civil::Date>().ok())
        else {
            return Ok(());
        };
        let today = sao_paulo_date(laravel::now().timestamp()).map_err(|_| field.reject("Informe uma data válida."))?;
        if date > today {
            return Err(field.reject("A data não pode estar no futuro."));
        }
        Ok(())
    }
}
