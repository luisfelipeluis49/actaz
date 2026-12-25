//! Counting backwards from an event, usually a hearing (#103, F4; #81 round 2).
//!
//! Rule (Gemini, #81 round 2, F4): `backward(event_date, N)`: (1) exclude the event day; (2) step back day by day,
//! skipping weekends, holidays, days without court business, court suspensions of deadlines and the Art. 220 CPC
//! recess, until N business days are reached; (3) the Nth business day reached is the last day to act. Skipping a day
//! always moves the date **earlier**, so the act keeps at least the statutory lead time; the date is never moved later.

use laravel::time::civil::Date;

use super::calendar::{NonWorkingDays, NonWorkingReason, is_in_recess};
use super::labour::recess_article;
use super::{
    Calculation, DeadlineError, DeadlineKind, DeadlineRequest, LengthUnit, MAX_WALK_DAYS, RULE_VERSION, StepKind,
    TrailStep, format_date_br, previous_day, push_warning, soft_target,
};

pub fn calculate(request: &DeadlineRequest, calendar: &dyn NonWorkingDays) -> Result<Calculation, DeadlineError> {
    if request.kind != DeadlineKind::Procedural
        || request.unit != LengthUnit::BusinessDays
        || request.doubled_reason.is_some()
        || request.alternate_trigger.is_some()
    {
        return Err(DeadlineError::InvalidBackwardDeadline);
    }

    let event = request.trigger_date;
    let reason = |date: Date| calendar.non_working_reason(&request.court, date);
    let mut trail = vec![step(
        event,
        StepKind::Trigger,
        "data do evento (audiência) — excluída da contagem para trás".to_string(),
        Some("Art. 224, caput, CPC"),
    )];

    let date = walk_back(request, &reason, event, &mut trail)?;

    let mut calculation = Calculation {
        fatal_date: date,
        soft_date: date,
        start_date: event,
        publication_date: None,
        effective_length: request.length,
        trail: Vec::new(),
        warnings: Vec::new(),
        rule_version: RULE_VERSION.to_string(),
        calendar_entries: Vec::new(),
        channels: None,
    };

    let date = move_boundary_earlier(request, &reason, date, &mut trail, &mut calculation)?;

    finish(request, calendar, event, date, trail, calculation)
}

fn walk_back(
    request: &DeadlineRequest,
    reason: &impl Fn(Date) -> Option<NonWorkingReason>,
    event: Date,
    trail: &mut Vec<TrailStep>,
) -> Result<Date, DeadlineError> {
    let mut date = event;
    let mut counted = 0;
    let mut in_recess_run = false;
    let mut walked = 0;
    while counted < request.length {
        date = previous_day(date)?;
        walked += 1;
        if walked > MAX_WALK_DAYS {
            return Err(DeadlineError::DateOutOfRange);
        }

        if is_in_recess(date) {
            push_recess_start(trail, date, in_recess_run);
            in_recess_run = true;
            continue;
        }
        in_recess_run = false;

        push_day_step(trail, date, reason(date), &mut counted);
    }
    Ok(date)
}

fn push_recess_start(trail: &mut Vec<TrailStep>, date: Date, in_recess_run: bool) {
    if !in_recess_run {
        trail.push(step(
            date,
            StepKind::Suspended,
            "recesso forense (20/12 a 20/01) — dias não contados na contagem para trás".to_string(),
            Some("Art. 220 CPC"),
        ));
    }
}

fn push_day_step(trail: &mut Vec<TrailStep>, date: Date, reason: Option<NonWorkingReason>, counted: &mut u32) {
    match reason {
        Some(r) if r.kind.stops_counting() => trail.push(step(
            date,
            StepKind::Skipped,
            format!("{} — não contado", r.description),
            Some(&r.legal_basis),
        )),
        r => {
            *counted += 1;
            let note = r.map(|r| format!(" ({}; conta)", r.description)).unwrap_or_default();
            trail.push(step(
                date,
                StepKind::Counted,
                format!("{counted}º dia útil antes do evento{note}"),
                Some("Art. 219 CPC"),
            ));
        }
    }
}

fn move_boundary_earlier(
    request: &DeadlineRequest,
    reason: &impl Fn(Date) -> Option<NonWorkingReason>,
    mut date: Date,
    trail: &mut Vec<TrailStep>,
    calculation: &mut Calculation,
) -> Result<Date, DeadlineError> {
    let nominal = date;
    if let Some(boundary) = reason(date).filter(|r| r.kind.postpones_boundary()) {
        let candidate = previous_full_business_day(reason, date)?;
        trail.push(step(
            candidate,
            StepKind::Postponed,
            format!(
                "último dia antecipado: {} em {} — dia útil inteiro anterior (nunca se adia)",
                boundary.description,
                format_date_br(nominal)
            ),
            Some("Art. 224 §1º CPC (por cautela)"),
        ));
        push_warning(
            calculation,
            "backward_boundary_moved_earlier",
            format!(
                "O {}º dia útil antes do evento ({}) tem {}. Por cautela, a data-limite foi antecipada para {} (na \
                 contagem para trás a data nunca é adiada).",
                request.length,
                format_date_br(nominal),
                boundary.description,
                format_date_br(candidate)
            ),
        );
        date = candidate;
    }
    Ok(date)
}

fn previous_full_business_day(
    reason: &impl Fn(Date) -> Option<NonWorkingReason>,
    date: Date,
) -> Result<Date, DeadlineError> {
    let mut candidate = date;
    for _ in 0..MAX_WALK_DAYS {
        candidate = previous_day(candidate)?;
        if !is_in_recess(candidate) && reason(candidate).is_none_or(|r| is_full_business_day(&r)) {
            break;
        }
    }
    Ok(candidate)
}

fn finish(
    request: &DeadlineRequest,
    calendar: &dyn NonWorkingDays,
    event: Date,
    date: Date,
    mut trail: Vec<TrailStep>,
    mut calculation: Calculation,
) -> Result<Calculation, DeadlineError> {
    trail.push(step(
        date,
        StepKind::Fatal,
        format!(
            "data-limite — {} dia(s) útil(eis) antes de {}",
            request.length,
            format_date_br(event)
        ),
        Some("Arts. 219 e 224 CPC (contagem para trás)"),
    ));

    let (soft_date, _) = soft_target(date, request.soft_offset_days, Date::MIN, &request.court, calendar)?;
    trail.push(step(
        soft_date,
        StepKind::SoftTarget,
        format!(
            "prazo interno — {} dia(s) útil(eis) antes da data-limite",
            request.soft_offset_days
        ),
        None,
    ));

    warn_backward_deadline(&mut calculation, event, request);

    calculation.fatal_date = date;
    calculation.soft_date = soft_date;
    calculation.trail = trail;
    Ok(calculation)
}

fn warn_backward_deadline(calculation: &mut Calculation, event: Date, request: &DeadlineRequest) {
    push_warning(
        calculation,
        "backward_deadline",
        format!(
            "Prazo contado para trás a partir de {} (dia do evento excluído): {} dia(s) útil(eis), pulando fins de \
             semana, feriados, dias sem expediente, suspensões de prazos e o recesso do {}. A data nunca é adiada; se o \
             juízo fixou outra antecedência ou contagem em dias corridos, prevalece o despacho.",
            format_date_br(event),
            request.length,
            recess_article(&request.court)
        ),
    );
}

fn is_full_business_day(reason: &NonWorkingReason) -> bool {
    !reason.kind.stops_counting() && !reason.kind.postpones_boundary()
}

fn step(date: Date, kind: StepKind, description: String, legal_basis: Option<&str>) -> TrailStep {
    TrailStep {
        date,
        kind,
        description,
        legal_basis: legal_basis.map(ToString::to_string),
    }
}
