//! Deterministic deadline engine (AGENTS.md rule 5): pure Rust, no I/O, no clock, never an LLM.
//!
//! Every rule is documented, with the statutory text it implements, in `docs/domain/deadlines.md`.
//! Changing any computation here requires bumping [`RULE_VERSION`] and adding tests that cite the rule.

mod backward;
mod calendar;
mod court_calendar;
mod procedural;
mod substantive;
mod superior_courts;

pub use substantive::add_months;

use laravel::prelude::Enum;
use laravel::time::{ToSpan, civil::Date};
use serde::{Deserialize, Serialize};

pub use calendar::{
    CourtRef, FixtureCalendar, NationalCalendar, NonWorkingDays, NonWorkingKind, NonWorkingReason, easter_sunday,
    is_in_recess,
};
pub use court_calendar::{CalendarEntryRef, CalendarEntryType, CourtCalendar, LocalCalendarEntry, OutageDetails};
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
pub const RULE_VERSION: &str = "2026-12-04.7";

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
    /// The date of an event (a hearing) the act must precede: the deadline is counted **backwards** from it, the event
    /// day excluded, in business days, and never moved later (#103, F4; e.g. CPC Art. 334 §5º, "com 10 (dez) dias de
    /// antecedência, contados da data da audiência").
    BackwardFromEvent,
}

impl TriggerKind {
    /// Triggers that come from an electronic portal (Domicílio Judicial Eletrônico or the court's own system), as
    /// opposed to the DJe/DJEN gazette (#103, F3).
    pub fn is_portal(self) -> bool {
        matches!(
            self,
            Self::Intimation | Self::TacitElectronic | Self::ElectronicCitationConfirmed
        )
    }

    /// Triggers that come from the electronic gazette (DJe/DJEN).
    pub fn is_gazette(self) -> bool {
        matches!(self, Self::Availability | Self::Publication)
    }
}

/// The second channel of the same act (#103, F3): the intimation through a portal (Domicílio Judicial Eletrônico or
/// the court's system) when the act was also published in the DJEN. Both dates are computed and the earlier one is
/// the fatal date (Tema 1.180 STJ × Res. CNJ 455/2022; earlier date when in doubt). The portal integration (#82)
/// fills it from the Domicílio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlternateTrigger {
    pub kind: TriggerKind,
    pub date: Date,
}

/// Which channel's date became the fatal date when a deadline has an [`AlternateTrigger`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdoptedChannel {
    /// The main trigger (the DJe/DJEN).
    Primary,
    /// The portal intimation.
    Alternate,
}

/// Both channels' results, stored with the calculation (#103, F3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelComparison {
    pub adopted: AdoptedChannel,
    pub primary_trigger_kind: TriggerKind,
    pub primary_trigger_date: Date,
    pub primary_fatal_date: Date,
    pub alternate_trigger_kind: TriggerKind,
    pub alternate_trigger_date: Date,
    pub alternate_fatal_date: Date,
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
    /// The portal intimation of the same act, when it also came through the DJEN (#103, F3). `None` for every
    /// deadline stored before rule version `2026-12-04.5`.
    pub alternate_trigger: Option<AlternateTrigger>,
}

impl DeadlineRequest {
    /// First day the calendar must cover for this request: backward deadlines walk back from the event, and a
    /// portal trigger may come before the DJEN one. Loading less would drop holidays and give a **later** backward
    /// date (#103, F4).
    pub fn calendar_from(&self) -> Date {
        let mut from = self.trigger_date;
        if let Some(alternate) = self.alternate_trigger {
            from = from.min(alternate.date);
        }
        if self.trigger_kind == TriggerKind::BackwardFromEvent {
            // N business days back, plus the Art. 220 recess and a year of holidays and suspensions as margin.
            let margin = i64::from(self.length).saturating_mul(2).saturating_add(400);
            from = from.checked_sub(margin.days()).unwrap_or(from);
        }
        from
    }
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
    /// Both channels' fatal dates when the request had an [`AlternateTrigger`] (#103, F3).
    #[serde(default)]
    pub channels: Option<ChannelComparison>,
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
    #[error(
        "A intimação pelo portal (Domicílio Judicial Eletrônico ou sistema do tribunal) só se combina com um prazo \
         processual cujo marco inicial seja a disponibilização ou a publicação no DJe/DJEN."
    )]
    InvalidAlternateTrigger,
    #[error("A contagem para trás a partir de uma audiência vale só para prazos processuais em dias úteis, sem dobra.")]
    InvalidBackwardDeadline,
}

/// Computes a deadline. Deterministic: the same request and calendar always give the same result.
pub fn calculate(request: &DeadlineRequest, calendar: &dyn NonWorkingDays) -> Result<Calculation, DeadlineError> {
    if request.length == 0 || request.length > MAX_LENGTH {
        return Err(DeadlineError::InvalidLength);
    }

    let Some(alternate) = request.alternate_trigger else {
        return calculate_single(request, calendar);
    };
    if request.kind != DeadlineKind::Procedural || !request.trigger_kind.is_gazette() || !alternate.kind.is_portal() {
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

    let mut entries = chosen.calendar_entries.clone();
    entries.extend(other.calendar_entries.iter().cloned());
    entries.sort();
    entries.dedup();
    chosen.calendar_entries = entries;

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
        (_, TriggerKind::BackwardFromEvent) => backward::calculate(request, calendar)?,
        (DeadlineKind::Procedural, _) => procedural::calculate(request, calendar)?,
        (DeadlineKind::Substantive, _) => substantive::calculate(request, calendar)?,
    };

    calendar_warnings(request, calendar, &mut calculation);
    superior_courts::warnings(request, &mut calculation);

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
