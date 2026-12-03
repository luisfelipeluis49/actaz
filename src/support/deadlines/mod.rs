//! Deterministic deadline engine (AGENTS.md rule 5): pure Rust, no I/O, no clock, never an LLM.
//!
//! Every rule is documented, with the statutory text it implements, in `docs/domain/deadlines.md`.
//! Changing any computation here requires bumping [`RULE_VERSION`] and adding tests that cite the rule.

mod calendar;
mod court_calendar;
mod procedural;
mod substantive;

pub use substantive::add_months;

use laravel::prelude::Enum;
use laravel::time::{ToSpan, civil::Date};
use serde::{Deserialize, Serialize};

pub use calendar::{
    CourtRef, FixtureCalendar, NationalCalendar, NonWorkingDays, NonWorkingKind, NonWorkingReason, easter_sunday,
    is_in_recess,
};
pub use court_calendar::{CalendarEntryRef, CalendarEntryType, CourtCalendar, LocalCalendarEntry, OutageDetails};

/// Identifies the rule set that produced a stored calculation, so later rule changes never silently rewrite history.
///
/// History (see `docs/domain/deadlines.md` §2 "Rule versions"): `.1` national calendar only; `.2` per-court calendar
/// (#25); `.3` Lei 5.010/1966 Art. 62 in the higher courts (#98); `.4` doubling warnings (#98); `.5` recess warning
/// periods for substantive deadlines (#98); `.6` judicial vs extrajudicial substantive deadlines (#98);
/// `.7` electronic citation confirmed trigger (#98); `.8` outage qualification, the "or" rule (#98);
/// `.9` earlier alternative when an outage postpones the start day (#98).
pub const RULE_VERSION: &str = "2026-12-03.10";

/// Upper bound on any day-by-day walk, so a misconfigured calendar can never loop forever.
const MAX_WALK_DAYS: u32 = 20_000;

pub const MAX_LENGTH: u32 = 3_650;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DeadlineKind {
    /// Prazo processual: business days (Art. 219 CPC).
    Procedural,
    /// Prazo material, prescricional or decadencial: Código Civil Art. 132.
    Substantive,
}

/// Whether a substantive deadline is met by filing a case in court or by an act outside court (#98, item 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SubstantiveNature {
    /// Met by filing a case, e.g. the decadência of the mandado de segurança (Lei 12.016/2009, Art. 23) or of the
    /// ação rescisória (Art. 975 CPC). Extended past any day without court business (Art. 975 §1º CPC). The default,
    /// and the reading of every substantive deadline stored before rule version `2026-12-03.6`.
    #[default]
    Judicial,
    /// Met outside court (e.g. a contractual notice). Extended only past weekends and civil holidays (CC Art. 132 §1º).
    Extrajudicial,
}

impl SubstantiveNature {
    pub fn label_pt(self) -> &'static str {
        match self {
            Self::Judicial => "judicial (ajuizamento)",
            Self::Extrajudicial => "extrajudicial",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TriggerKind {
    /// Date the notice became available in the electronic gazette (DJe/DJEN).
    Availability,
    /// Publication date (already the first business day after availability).
    Publication,
    /// Date of an intimation such as an electronic consultation (Lei 11.419/2006, Art. 5º §1º).
    Intimation,
    /// Date an electronic intimation was sent; deemed received 10 calendar days later (Art. 5º §3º).
    TacitElectronic,
    /// The user states the start day (dia do começo) directly.
    Manual,
    /// Date the party confirmed receipt of an electronic citation (CPC Art. 231 IX; Res. CNJ 455/2022 Art. 20 §3º-B):
    /// the response deadline starts to run on the 5th business day after it (#98, item 5).
    ElectronicCitationConfirmed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum LengthUnit {
    BusinessDays,
    Days,
    Months,
    Years,
}

/// Why a procedural deadline is doubled. Always chosen by the user, never inferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DoubledReason {
    /// Art. 180 CPC.
    PublicProsecutor,
    /// Art. 183 CPC.
    PublicTreasury,
    /// Art. 186 CPC.
    PublicDefender,
    /// Art. 229 CPC.
    CoPartiesDistinctCounsel,
}

impl DoubledReason {
    pub fn legal_basis(self) -> &'static str {
        match self {
            Self::PublicProsecutor => "Art. 180 CPC",
            Self::PublicTreasury => "Art. 183 CPC",
            Self::PublicDefender => "Art. 186 CPC",
            Self::CoPartiesDistinctCounsel => "Art. 229 CPC",
        }
    }

    pub fn label_pt(self) -> &'static str {
        match self {
            Self::PublicProsecutor => "Ministério Público",
            Self::PublicTreasury => "Fazenda Pública",
            Self::PublicDefender => "Defensoria Pública",
            Self::CoPartiesDistinctCounsel => "Litisconsortes com procuradores distintos",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeadlineRequest {
    pub kind: DeadlineKind,
    pub trigger_kind: TriggerKind,
    pub trigger_date: Date,
    pub length: u32,
    pub unit: LengthUnit,
    pub doubled_reason: Option<DoubledReason>,
    /// Substantive deadlines only; `None` means [`SubstantiveNature::Judicial`] (#98). Ignored for procedural ones.
    pub substantive_nature: Option<SubstantiveNature>,
    pub court: CourtRef,
    /// Business days between the internal target (`soft_deadline`) and the fatal date.
    pub soft_offset_days: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Trigger,
    Publication,
    StartDay,
    Counted,
    Skipped,
    Suspended,
    Postponed,
    Doubled,
    Fatal,
    SoftTarget,
}

/// One line of the calculation trail (memória de cálculo). Descriptions are user-facing pt-BR.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrailStep {
    pub date: Date,
    pub kind: StepKind,
    pub description: String,
    pub legal_basis: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Calculation {
    pub fatal_date: Date,
    pub soft_date: Date,
    /// The excluded start day (dia do começo) after every adjustment.
    pub start_date: Date,
    pub publication_date: Option<Date>,
    pub effective_length: u32,
    pub trail: Vec<TrailStep>,
    pub warnings: Vec<Warning>,
    pub rule_version: String,
    /// Per-court calendar entry revisions in force during the calculation window (#25). Empty for national-only
    /// calendars and for calculations stored before rule version `2026-12-03.2`.
    #[serde(default)]
    pub calendar_entries: Vec<CalendarEntryRef>,
}

impl Calculation {
    pub fn has_warning(&self, code: &str) -> bool {
        self.warnings.iter().any(|w| w.code == code)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DeadlineError {
    #[error("Prazos processuais são contados em dias úteis (Art. 219 CPC).")]
    ProceduralRequiresBusinessDays,
    #[error("Prazos materiais são contados em dias corridos, meses ou anos (Art. 132 do Código Civil).")]
    SubstantiveRequiresCalendarUnit,
    #[error(
        "A contagem em dobro só se aplica a prazos processuais (Arts. 180, 183, 186 e 229 CPC); prazos materiais, \
         como decadência e prescrição, nunca são dobrados."
    )]
    DoublingRequiresProcedural,
    #[error("O prazo deve ter entre 1 e 3650 unidades.")]
    InvalidLength,
    #[error("A data calculada está fora do intervalo suportado.")]
    DateOutOfRange,
}

/// Computes a deadline. Deterministic: the same request and calendar always give the same result.
pub fn calculate(request: &DeadlineRequest, calendar: &dyn NonWorkingDays) -> Result<Calculation, DeadlineError> {
    if request.length == 0 || request.length > MAX_LENGTH {
        return Err(DeadlineError::InvalidLength);
    }

    let mut calculation = match request.kind {
        DeadlineKind::Procedural => procedural::calculate(request, calendar)?,
        DeadlineKind::Substantive => substantive::calculate(request, calendar)?,
    };

    calendar_warnings(request, calendar, &mut calculation);

    let window_start = request.trigger_date.min(calculation.start_date);
    let window_end = calculation
        .trail
        .iter()
        .map(|step| step.date)
        .max()
        .unwrap_or(calculation.fatal_date)
        .max(calculation.fatal_date);
    calculation.calendar_entries = calendar.entry_refs(&request.court, window_start, window_end);

    Ok(calculation)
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

    if !has_local_calendar {
        let scope = if request.court.observes_federal_justice_holidays() {
            "feriados nacionais, os feriados da Justiça Federal e dos Tribunais Superiores (Lei 5.010/1966, Art. 62)"
        } else {
            "feriados nacionais"
        };
        let recess = if request.kind == DeadlineKind::Procedural {
            " e o recesso do Art. 220 CPC"
        } else {
            ""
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

    if !request.court.observes_federal_justice_holidays() && !has_local_calendar {
        push_warning(
            calculation,
            "movable_court_holidays_not_applied",
            "Carnaval, Semana Santa, 11/08, 01/11 e 08/12 só são aplicados à Justiça Federal e aos Tribunais Superiores \
             (STJ, TST, TSE e STM; Lei 5.010/1966, Art. 62). Para os demais tribunais, inclusive o STF, dependem do \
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
