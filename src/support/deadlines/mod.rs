//! Deterministic deadline engine (AGENTS.md rule 5): pure Rust, no I/O, no clock, never an LLM.
//!
//! Every rule is documented, with the statutory text it implements, in `docs/domain/deadlines.md`.
//! Changing any computation here requires bumping [`RULE_VERSION`] and adding tests that cite the rule.

mod backward;
mod by_hand;
mod calendar;
mod court_calendar;
mod criminal;
mod criminal_walk;
mod labour;
mod procedural;
mod procedural_walk;
mod substantive;
mod superior_courts;
mod types;

pub use by_hand::{HAND_BASES, HandBasis, HandDate, set_by_hand};
pub use criminal::RECESS_UNANSWERED;
pub use substantive::add_months;
pub use types::{
    AdoptedChannel, AlternateTrigger, Calculation, ChannelComparison, DeadlineError, DeadlineKind, DeadlineRequest,
    DoubledReason, LengthUnit, RecessRule, StepKind, SubstantiveNature, TrailStep, TriggerKind, Warning,
};

use laravel::time::{ToSpan, civil::Date};

pub use calendar::{
    CourtRef, FixtureCalendar, NationalCalendar, NonWorkingDays, NonWorkingKind, NonWorkingReason, easter_sunday,
    is_in_recess,
};
pub use court_calendar::{
    CalendarEntryRef, CalendarEntryType, CourtCalendar, LocalCalendarEntry, OutageDetails, UnitCoverage,
};
pub use superior_courts::{STF_SEGMENT, STJ_SEGMENT, touches_vacation};

/// Identifies the rule set that produced a stored calculation, so later rule changes never silently rewrite history.
///
/// History (see `docs/domain/deadlines.md` §2 "Rule versions"): `.1` national calendar only; `.2` per-court calendar
/// (#25); `.3` Lei 5.010/1966 Art. 62 in the higher courts (#98); `.4` doubling warnings (#98); `.5` recess warning
/// periods for substantive deadlines (#98); `.6` judicial vs extrajudicial substantive deadlines (#98);
/// `.7` electronic citation confirmed trigger (#98); `.8` outage qualification, the "or" rule (#98);
/// `.9` earlier alternative when an outage postpones the start day (#98); `.10` civil-holiday flag (#100).
/// `2026-12-04.1` doubling warnings tell legal from case-law bans (#103, I2); `.2` partial hours postponing the end
/// day warn to file by the original date (#103, I8); `.3` electronic citation: the 4th business day is never
/// protracted (#103, I5); `.4` backward counting from a hearing (#103, F4); `.5` the same act via DJEN and a portal,
/// the earlier date wins (#103, F3); `.6` STF and STJ warnings: férias, "DJ do dia", personal intimation (#104);
/// `.7` Lei 5.010/1966 Art. 62 days also at the STF (#81 round 2, H4).
/// `2026-12-22.1` warns when no court unit was chosen, or it has no holidays on file for a year used (#430).
/// `2026-12-25.1` labour courts cite the CLT (arts. 775 and 775-A) first, the CPC as support (#429). Dates unchanged.
/// `2026-12-25.2` a date set by hand enters the trail with its article (#519).
/// `2026-12-25.3` criminal procedural deadlines: calendar days (CPP arts. 798 and 798-A, #519). Others unchanged.
pub const RULE_VERSION: &str = "2026-12-25.3";

/// Upper bound on any day-by-day walk, so a misconfigured calendar can never loop forever.
const MAX_WALK_DAYS: u32 = 20_000;

pub const MAX_LENGTH: u32 = 3_650;

/// Computes a deadline. Deterministic: the same request and calendar always give the same result.
pub fn calculate(request: &DeadlineRequest, calendar: &dyn NonWorkingDays) -> Result<Calculation, DeadlineError> {
    if request.length == 0 || request.length > MAX_LENGTH {
        return Err(DeadlineError::InvalidLength);
    }

    let Some(alternate) = request.alternate_trigger else {
        return calculate_single(request, calendar);
    };
    let gazette_and_portal = request.trigger_kind.is_gazette() && alternate.kind.is_portal();
    if request.kind == DeadlineKind::Substantive || !gazette_and_portal {
        return Err(DeadlineError::InvalidAlternateTrigger);
    }

    let primary_request = DeadlineRequest {
        alternate_trigger: None,
        ..request.clone()
    };
    let alternate_request = DeadlineRequest {
        trigger_kind: alternate.kind,
        trigger_date: alternate.date,
        ..primary_request.clone()
    };
    let primary = calculate_single(&primary_request, calendar)?;
    let alternate_calculation = calculate_single(&alternate_request, calendar)?;
    Ok(adopt_earlier_channel(
        &primary_request,
        primary,
        &alternate_request,
        alternate_calculation,
    ))
}

/// #103, F3 (Tema 1.180 STJ × Res. CNJ 455/2022): the earlier fatal date is adopted, the other is shown in a warning
/// with the text of the #81 round-2 decision. On a tie the DJEN calculation is kept.
fn adopt_earlier_channel(
    primary_request: &DeadlineRequest,
    primary: Calculation,
    alternate_request: &DeadlineRequest,
    alternate: Calculation,
) -> Calculation {
    let adopted = if alternate.fatal_date < primary.fatal_date {
        AdoptedChannel::Alternate
    } else {
        AdoptedChannel::Primary
    };
    let channels = ChannelComparison {
        adopted,
        primary_trigger_kind: primary_request.trigger_kind,
        primary_trigger_date: primary_request.trigger_date,
        primary_fatal_date: primary.fatal_date,
        alternate_trigger_kind: alternate_request.trigger_kind,
        alternate_trigger_date: alternate_request.trigger_date,
        alternate_fatal_date: alternate.fatal_date,
    };
    let (mut chosen, other) = match adopted {
        AdoptedChannel::Primary => (primary, alternate),
        AdoptedChannel::Alternate => (alternate, primary),
    };

    merge_calendar_entries(&mut chosen, &other);

    let message = format!(
        "Duplicidade de canais (Tema 1.180 STJ × Res. CNJ 455/2022): data mais cedo adotada ({}). Data pelo outro \
         canal: {}. Conferir certidão nos autos.",
        format_date_br(chosen.fatal_date),
        format_date_br(other.fatal_date)
    );
    push_warning(&mut chosen, "duplicate_channels", message);
    chosen.channels = Some(channels);
    chosen
}

fn calculate_single(request: &DeadlineRequest, calendar: &dyn NonWorkingDays) -> Result<Calculation, DeadlineError> {
    let mut calculation = match (request.kind, request.trigger_kind) {
        (DeadlineKind::Criminal, _) => criminal::calculate(request, calendar)?,
        (_, TriggerKind::BackwardFromEvent) => backward::calculate(request, calendar)?,
        (DeadlineKind::Procedural, _) => procedural::calculate(request, calendar)?,
        (DeadlineKind::Substantive, _) => substantive::calculate(request, calendar)?,
    };

    calendar_warnings(request, calendar, &mut calculation);
    superior_courts::warnings(request, &mut calculation);
    if request.kind == DeadlineKind::Procedural && request.court.is_labour_justice() {
        labour::cite(&mut calculation.trail);
    }

    let (window_start, window_end) = calculation_window(request, &calculation);
    calculation.calendar_entries = calendar.entry_refs(&request.court, window_start, window_end);

    Ok(calculation)
}

/// First and last day a calculation looked at: the trigger, every trail step and the fatal date. Backward deadlines
/// end before their trigger, so both ends are taken as min and max.
pub(crate) fn calculation_window(request: &DeadlineRequest, calculation: &Calculation) -> (Date, Date) {
    let dates = calculation.trail.iter().map(|step| step.date).chain([
        request.trigger_date,
        calculation.start_date,
        calculation.fatal_date,
    ]);
    let start = dates.clone().min().unwrap_or(request.trigger_date);
    let end = dates.max().unwrap_or(request.trigger_date);
    (start, end)
}

/// Walks back `offset` business days from the fatal date; never later than the fatal date (internal target).
pub fn soft_target(
    fatal: Date,
    offset: u32,
    floor: Date,
    court: &CourtRef,
    calendar: &dyn NonWorkingDays,
) -> Result<(Date, bool), DeadlineError> {
    let mut date = fatal;
    let mut remaining = offset;
    let mut walked = 0;

    while remaining > 0 {
        date = previous_day(date)?;
        walked += 1;
        if walked > MAX_WALK_DAYS {
            return Err(DeadlineError::DateOutOfRange);
        }
        if !is_excluded(calendar, court, date) {
            remaining -= 1;
        }
    }

    if date < floor {
        return Ok((floor.min(fatal), true));
    }

    Ok((date, false))
}

/// Whether a day is excluded from business-day counting by the calendar (weekend, holiday, no forensic business, suspension).
pub fn is_excluded(calendar: &dyn NonWorkingDays, court: &CourtRef, date: Date) -> bool {
    calendar
        .non_working_reason(court, date)
        .is_some_and(|reason| reason.kind.excludes_day())
}

/// Adds `n` business days to `date` (used for UI horizons such as "next 5 business days"; not for fatal dates).
pub fn add_business_days(
    calendar: &dyn NonWorkingDays,
    court: &CourtRef,
    date: Date,
    n: u32,
) -> Result<Date, DeadlineError> {
    let mut current = date;
    let mut remaining = n;
    let mut walked = 0;

    while remaining > 0 {
        current = next_day(current)?;
        walked += 1;
        if walked > MAX_WALK_DAYS {
            return Err(DeadlineError::DateOutOfRange);
        }
        if !is_excluded(calendar, court, current) {
            remaining -= 1;
        }
    }

    Ok(current)
}

pub fn format_date_br(date: Date) -> String {
    format!("{:02}/{:02}/{:04}", date.day(), date.month(), date.year())
}

fn calendar_warnings(request: &DeadlineRequest, calendar: &dyn NonWorkingDays, calculation: &mut Calculation) {
    let has_local_calendar = calendar.has_local_calendar(&request.court);

    warn_court_calendar_missing(request, calculation, has_local_calendar);

    if !request.court.observes_federal_justice_holidays() && !has_local_calendar {
        push_warning(
            calculation,
            "movable_court_holidays_not_applied",
            "Carnaval, Semana Santa, 11/08, 01/11 e 08/12 só são aplicados à Justiça Federal e aos Tribunais Superiores \
             (STF, STJ, TST, TSE e STM; Lei 5.010/1966, Art. 62). Para os demais tribunais, dependem do \
             calendário local do tribunal."
                .to_string(),
        );
    }

    if calculation.start_date.year() < 2003 || calculation.fatal_date.year() < 2003 {
        push_warning(
            calculation,
            "calendar_before_2003",
            "O calendário nacional foi validado apenas a partir de 2003 (Lei 10.607/2002).".to_string(),
        );
    }
}

fn warn_court_calendar_missing(request: &DeadlineRequest, calculation: &mut Calculation, has_local_calendar: bool) {
    if !has_local_calendar && request.trigger_kind == TriggerKind::BackwardFromEvent {
        // Counting backwards, a missing holiday makes the date LATER than the real one: the opposite of the
        // forward case, so the user is told plainly (#103, F4).
        push_warning(
            calculation,
            "court_calendar_missing",
            "Calendário específico do tribunal não configurado: na contagem para trás, feriados locais e suspensões \
             não cadastrados deixam a data-limite calculada MAIS TARDE que a real. Confira o calendário do tribunal \
             e, na dúvida, cumpra antes."
                .to_string(),
        );
    } else if !has_local_calendar {
        let scope = if request.court.observes_federal_justice_holidays() {
            "feriados nacionais, os feriados da Justiça Federal e dos Tribunais Superiores (Lei 5.010/1966, Art. 62)"
        } else {
            "feriados nacionais"
        };
        let recess = if request.kind == DeadlineKind::Procedural {
            format!(" e o recesso do {}", labour::recess_article(&request.court))
        } else {
            String::new()
        };
        push_warning(
            calculation,
            "court_calendar_missing",
            format!(
                "Calendário específico do tribunal não configurado: o cálculo considera {scope}{recess} \
                 e apenas as entradas locais já cadastradas. Feriados locais e suspensões não considerados fazem a data calculada ficar mais cedo que a real \
                 (direção conservadora); confira o calendário do tribunal."
            ),
        );
    }
}

fn merge_calendar_entries(chosen: &mut Calculation, other: &Calculation) {
    let mut entries = chosen.calendar_entries.clone();
    entries.extend(other.calendar_entries.iter().cloned());
    entries.sort();
    entries.dedup();
    chosen.calendar_entries = entries;
}

pub(crate) fn push_warning(calculation: &mut Calculation, code: &str, message: String) {
    calculation.warnings.push(Warning {
        code: code.to_string(),
        message,
    });
}

pub(crate) fn next_day(date: Date) -> Result<Date, DeadlineError> {
    date.tomorrow().map_err(|_| DeadlineError::DateOutOfRange)
}

pub(crate) fn previous_day(date: Date) -> Result<Date, DeadlineError> {
    date.yesterday().map_err(|_| DeadlineError::DateOutOfRange)
}

pub(crate) fn plus_days(date: Date, days: u32) -> Result<Date, DeadlineError> {
    date.checked_add(i64::from(days).days())
        .map_err(|_| DeadlineError::DateOutOfRange)
}
