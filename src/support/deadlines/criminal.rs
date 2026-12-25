//! Criminal procedural deadlines (#519): calendar days (CPP art. 798), the first day left out, the last one moved off a
//! day without court work, and the suspension from 20/12 to 20/01 with its exceptions (art. 798-A). Statutory text:
//! docs/domain/legal-references.md. When a rule is not clear the earlier date is adopted and the other one is shown.

use super::calendar::NonWorkingDays;
use super::criminal_walk::Count;
use super::{
    Calculation, DeadlineError, DeadlineRequest, DoubledReason, LengthUnit, RULE_VERSION, RecessRule, StepKind,
    TrailStep, TriggerKind, format_date_br, push_warning, soft_target,
};

pub fn calculate(request: &DeadlineRequest, calendar: &dyn NonWorkingDays) -> Result<Calculation, DeadlineError> {
    check(request)?;
    let suspends = request.recess == Some(RecessRule::Suspended);
    let count = Count::run(request, calendar, suspends)?;
    let mut calculation = finish(request, calendar, count)?;
    if request.recess.is_none() {
        warn_unanswered(request, calendar, &mut calculation)?;
    }
    rule_warnings(request, &mut calculation);
    Ok(calculation)
}

/// What criminal procedure does not have is refused, never counted by a civil rule.
fn check(request: &DeadlineRequest) -> Result<(), DeadlineError> {
    if request.unit != LengthUnit::Days {
        return Err(DeadlineError::CriminalRequiresCalendarDays);
    }
    if request.trigger_kind == TriggerKind::ElectronicCitationConfirmed {
        return Err(DeadlineError::CriminalElectronicCitation);
    }
    match request.doubled_reason {
        None | Some(DoubledReason::PublicDefender) => Ok(()),
        Some(_) => Err(DeadlineError::CriminalDoubling),
    }
}

fn finish(
    request: &DeadlineRequest,
    calendar: &dyn NonWorkingDays,
    count: Count<'_>,
) -> Result<Calculation, DeadlineError> {
    let (soft_date, clamped) = soft_target(
        count.fatal,
        request.soft_offset_days,
        count.start,
        &request.court,
        calendar,
    )?;
    let mut calculation = Calculation {
        fatal_date: count.fatal,
        soft_date,
        start_date: count.start,
        publication_date: count.publication,
        effective_length: count.length,
        trail: count.trail,
        warnings: Vec::new(),
        rule_version: RULE_VERSION.to_string(),
        calendar_entries: Vec::new(),
        channels: None,
    };
    calculation.trail.push(TrailStep {
        date: soft_date,
        kind: StepKind::SoftTarget,
        description: format!(
            "prazo interno — {} dia(s) útil(eis) antes do vencimento",
            request.soft_offset_days
        ),
        legal_basis: None,
    });
    carry_warnings(&mut calculation, count.warnings, clamped);
    Ok(calculation)
}

fn carry_warnings(calculation: &mut Calculation, warnings: Vec<(&'static str, String)>, clamped: bool) {
    for (code, message) in warnings {
        push_warning(calculation, code, message);
    }
    if clamped {
        push_warning(
            calculation,
            "soft_deadline_clamped",
            "O prazo interno foi ajustado para não ficar antes do início do prazo.".to_string(),
        );
    }
}

/// Nobody said whether an exception of art. 798-A applies: the earlier date rules, and the other one is shown.
fn warn_unanswered(
    request: &DeadlineRequest,
    calendar: &dyn NonWorkingDays,
    calculation: &mut Calculation,
) -> Result<(), DeadlineError> {
    let suspended = Count::run(request, calendar, true)?.fatal;
    if suspended != calculation.fatal_date {
        let message = format!(
            "Falta dizer se há réu preso, violência doméstica (Lei Maria da Penha) ou medida urgente. Sem resposta, \
             vale a data mais cedo ({}), sem a suspensão de 20/12 a 20/01. Se nenhuma exceção se aplicar, o prazo \
             vence em {} (Art. 798-A CPP).",
            format_date_br(calculation.fatal_date),
            format_date_br(suspended)
        );
        push_warning(calculation, RECESS_UNANSWERED, message);
    }
    Ok(())
}

/// The forms that a person fills in do not save a deadline that carries this warning.
pub const RECESS_UNANSWERED: &str = "criminal_recess_unanswered";

fn rule_warnings(request: &DeadlineRequest, calculation: &mut Calculation) {
    if request.recess == Some(RecessRule::Urgent) {
        push_warning(
            calculation,
            "criminal_urgent_needs_order",
            "Medida urgente só afasta a suspensão com despacho fundamentado do juízo competente (Art. 798-A, III, \
             CPP): confira se ele existe nos autos."
                .to_string(),
        );
    }
    if request.trigger_kind == TriggerKind::Manual {
        push_warning(
            calculation,
            "criminal_manual_trigger",
            "No processo penal o prazo corre da intimação, da audiência em que a decisão foi proferida ou da ciência \
             inequívoca (Art. 798, § 5º, CPP; Súmula 710 STF), não da juntada do mandado. Confira a data informada."
                .to_string(),
        );
    }
    if request.doubled_reason.is_some() {
        push_warning(
            calculation,
            "criminal_defender_doubling",
            "O prazo em dobro é da Defensoria Pública (LC 80/1994, Arts. 44, I, 89, I, e 128, I) e conta da intimação \
             pessoal. Confirme antes de usar para defensor dativo ou núcleo de prática jurídica."
                .to_string(),
        );
    }
}
