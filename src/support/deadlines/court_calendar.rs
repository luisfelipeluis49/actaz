//! Per-court calendar (#25): an in-memory snapshot of the calendar entries that apply to one court and firm.
//!
//! The database loader (`models::calendar_entry::court_calendar`) builds it before calling the engine, so the
//! engine stays pure. National statutory days are always delegated to [`NationalCalendar`].
//! The effect of each entry type is documented in `docs/domain/court-calendar.md`.

use std::collections::BTreeSet;

use laravel::prelude::Enum;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use super::calendar::{CourtRef, NationalCalendar, NonWorkingDays, NonWorkingKind, NonWorkingReason};
use super::{
    Calculation, DeadlineError, DeadlineRequest, StepKind, TriggerKind, calculate, calculation_window, format_date_br,
    push_warning,
};

/// Identifies one revision of a calendar entry; stored in the calculation so later changes stay auditable.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CalendarEntryRef {
    pub entry_key: String,
    pub revision: i32,
}

/// What a calendar entry does to a deadline. The contract with the engine is [`CalendarEntryType::kind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum CalendarEntryType {
    /// Holiday declared by law or by the court (Art. 216 CPC).
    Holiday,
    /// "Suspensão do expediente": a day without forensic business (Art. 216 CPC).
    NoCourtBusiness,
    /// Court recess, e.g. TJSP 01–06/01 and 20–31/12 (RITJSP Art. 116 §2º). Not the Art. 220 CPC suspension.
    Recess,
    /// Court open, counting suspended (e.g. a vara's system migration).
    DeadlineSuspension,
    /// Court opened late or closed early (Art. 224 §1º CPC): only moves a start or end day.
    PartialHours,
    /// Qualifying unavailability of the electronic system (Art. 224 §1º CPC; Lei 11.419/2006, Art. 10 §2º).
    SystemUnavailability,
}

impl CalendarEntryType {
    pub const ALL: [Self; 6] = [
        Self::Holiday,
        Self::NoCourtBusiness,
        Self::Recess,
        Self::DeadlineSuspension,
        Self::PartialHours,
        Self::SystemUnavailability,
    ];

    pub fn kind(self) -> NonWorkingKind {
        match self {
            // Court-calendar holidays are court-only unless the entry is marked civil (`civil_holiday`, then
            // `NonWorkingKind::Holiday`; see `LocalCalendarEntry::kind`). Court-only ones never extend an
            // extrajudicial deadline (#98, item 2).
            Self::Holiday | Self::Recess => NonWorkingKind::CourtHoliday,
            Self::NoCourtBusiness => NonWorkingKind::NoForensicBusiness,
            Self::DeadlineSuspension => NonWorkingKind::DeadlineSuspension,
            Self::PartialHours => NonWorkingKind::PartialHours,
            Self::SystemUnavailability => NonWorkingKind::SystemUnavailable,
        }
    }

    pub fn label_pt(self) -> &'static str {
        match self {
            Self::Holiday => "feriado",
            Self::NoCourtBusiness => "sem expediente forense",
            Self::Recess => "recesso forense",
            Self::DeadlineSuspension => "suspensão de prazos",
            Self::PartialHours => "expediente reduzido",
            Self::SystemUnavailability => "indisponibilidade do sistema",
        }
    }

    /// Whether the entry type marks a full non-working day, used to tell a configured calendar year.
    pub fn is_full_day_closure(self) -> bool {
        self.kind().excludes_day()
    }

    /// Lower wins when several entries cover one day: closures first, then suspensions, then boundary-only effects.
    fn precedence(self) -> u8 {
        match self {
            Self::Holiday => 0,
            Self::Recess => 1,
            Self::NoCourtBusiness => 2,
            Self::DeadlineSuspension => 3,
            Self::PartialHours => 4,
            Self::SystemUnavailability => 5,
        }
    }
}

/// Minutes of the 60-minute threshold (Res. CNJ 185/2013 Art. 11 I; Res. CNJ 455/2022 Art. 8º I).
const OUTAGE_THRESHOLD_MINUTES: u32 = 60;

/// What is known about a system outage on one day (#98, item 6). Res. CNJ 185/2013 Art. 11: deadlines ending that day
/// are extended when "I – a indisponibilidade for superior a 60 (sessenta) minutos, ininterruptos ou não, se ocorrida
/// entre 6h00 e 23h00; ou II – ocorrer indisponibilidade entre 23h00 e 24h00". A court act may also grant it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutageDetails {
    /// Minutes of outage between 06h and 23h, continuous or not.
    pub daytime_minutes: u32,
    /// Any outage between 23h and 24h.
    pub late_night: bool,
    /// A court act (portaria, certidão) grants the extension.
    pub extension_granted: bool,
}

impl OutageDetails {
    fn exceeds_threshold(self) -> bool {
        self.daytime_minutes > OUTAGE_THRESHOLD_MINUTES
    }

    /// The "or" rule: a court act, or more than 60 minutes between 06h and 23h, or any outage between 23h and 24h.
    pub fn qualifies(self) -> bool {
        self.extension_granted || self.exceeds_threshold() || self.late_night
    }

    /// Qualifies under Res. 185's "ou" but not under the "e" of Res. 455 Art. 8º's original text, and no act grants it.
    pub fn qualifies_only_under_or_reading(self) -> bool {
        self.qualifies() && !self.extension_granted && !(self.exceeds_threshold() && self.late_night)
    }

    pub fn describe_pt(self) -> String {
        let mut parts = vec![format!("{} min entre 6h e 23h", self.daytime_minutes)];
        if self.late_night {
            parts.push("indisponibilidade entre 23h e 24h".to_string());
        }
        if self.extension_granted {
            parts.push("ato do tribunal prorroga".to_string());
        }
        parts.join("; ")
    }
}

/// One active entry revision, already filtered for the court, firm and records medium.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalCalendarEntry {
    pub entry_ref: CalendarEntryRef,
    pub entry_type: CalendarEntryType,
    pub starts_on: Date,
    pub ends_on: Date,
    pub title: String,
    pub legal_basis: String,
    /// Outage details for `system_unavailability` entries (#98). `None` for other types and for outage entries
    /// recorded before the fields existed, which keep their effect: treated as "a court act grants the extension".
    pub outage: Option<OutageDetails>,
    /// A holiday that is also a state or municipal civil holiday: it extends extrajudicial substantive deadlines
    /// (Código Civil Art. 132 §1º). `false` = court-only, which never extends them (#98, item 2).
    pub civil_holiday: bool,
}

impl LocalCalendarEntry {
    fn kind(&self) -> NonWorkingKind {
        if self.civil_holiday && self.entry_type == CalendarEntryType::Holiday {
            NonWorkingKind::Holiday
        } else {
            self.entry_type.kind()
        }
    }

    /// Whether the entry has any effect on a deadline. An outage that does not qualify has none.
    pub fn takes_effect(&self) -> bool {
        self.entry_type != CalendarEntryType::SystemUnavailability || self.outage.is_none_or(OutageDetails::qualifies)
    }

    fn outage_or_only(&self) -> bool {
        self.entry_type == CalendarEntryType::SystemUnavailability
            && self.outage.is_some_and(OutageDetails::qualifies_only_under_or_reading)
    }

    pub fn covers(&self, date: Date) -> bool {
        self.starts_on <= date && date <= self.ends_on
    }

    pub fn intersects(&self, from: Date, to: Date) -> bool {
        self.starts_on <= to && from <= self.ends_on
    }
}

/// What is known about the days of the court's units (comarca, foro, subseção) in a calculation (#430).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnitCoverage {
    /// The court has unit calendars and no unit was used.
    NotChosen,
    /// A unit was used. `years` are the ones for which it has an applied entry of its own.
    Chosen { years: BTreeSet<i16> },
}

/// Calendar for one court: national days from code, plus the court's (and firm's) entries.
#[derive(Clone, Debug, Default)]
pub struct CourtCalendar {
    entries: Vec<LocalCalendarEntry>,
    covered_years: BTreeSet<i16>,
    records_specific: Vec<LocalCalendarEntry>,
    unit_coverage: Option<UnitCoverage>,
}

impl CourtCalendar {
    /// `covered_years` are the years whose court calendar is known to be complete (`court_calendar_years`).
    pub fn new(entries: Vec<LocalCalendarEntry>, covered_years: impl IntoIterator<Item = i16>) -> Self {
        Self {
            entries,
            covered_years: covered_years.into_iter().collect(),
            records_specific: Vec::new(),
            unit_coverage: None,
        }
    }

    /// What this calendar knows about the court's units (#430). The calculation says what is missing.
    pub fn with_unit_coverage(mut self, coverage: Option<UnitCoverage>) -> Self {
        self.unit_coverage = coverage;
        self
    }

    /// Entries limited to electronic or physical records. They are not applied while the case's medium is
    /// unknown (the conservative direction) and are reported in a warning instead.
    pub fn with_records_specific(mut self, entries: Vec<LocalCalendarEntry>) -> Self {
        self.records_specific = entries;
        self
    }

    pub fn covered_years(&self) -> &BTreeSet<i16> {
        &self.covered_years
    }

    /// Runs the engine with this calendar and adds the coverage warnings only a per-court calendar can know.
    pub fn calculate(&self, request: &DeadlineRequest) -> Result<Calculation, DeadlineError> {
        let mut calculation = calculate(request, self)?;
        self.coverage_warnings(request, &mut calculation);
        Ok(calculation)
    }

    fn coverage_warnings(&self, request: &DeadlineRequest, calculation: &mut Calculation) {
        // Backward deadlines (#103, F4) end before their trigger, and a portal trigger (F3) may precede the DJEN
        // one, so the window is the min and max of every date the calculation used.
        let (mut from, mut to) = calculation_window(request, calculation);
        if let Some(alternate) = request.alternate_trigger {
            from = from.min(alternate.date);
            to = to.max(alternate.date);
        }
        let backward = request.trigger_kind == TriggerKind::BackwardFromEvent;

        self.warn_missing_years(calculation, from, to, backward);
        self.warn_unit_coverage(calculation, from, to, backward);
        self.outage_warnings(calculation);
        self.warn_records_specific(calculation, from, to);
    }

    fn warn_missing_years(&self, calculation: &mut Calculation, from: Date, to: Date, backward: bool) {
        if !self.covered_years.is_empty() {
            let missing: Vec<String> = (from.year()..=to.year())
                .filter(|year| !self.covered_years.contains(year))
                .map(|year| year.to_string())
                .collect();
            if !missing.is_empty() {
                let effect = if backward {
                    "o que, na contagem para trás, deixa a data-limite calculada MAIS TARDE que a real: na dúvida, \
                     cumpra antes"
                } else {
                    "o que deixa a data calculada mais cedo que a real (direção conservadora)"
                };
                push_warning(
                    calculation,
                    "court_calendar_year_missing",
                    format!(
                        "O calendário do tribunal não está completo para {}: feriados e suspensões locais desse \
                         período podem faltar, {effect}.",
                        missing.join(", ")
                    ),
                );
            }
        }
    }

    /// An old entry does not cover the calculation: each year of the window needs one of the unit's own.
    fn warn_unit_coverage(&self, calculation: &mut Calculation, from: Date, to: Date, backward: bool) {
        let (code, missing) = match &self.unit_coverage {
            None => return,
            Some(UnitCoverage::NotChosen) => (
                "court_unit_not_chosen",
                "Sem comarca ou unidade judiciária: os feriados municipais e as suspensões locais não foram \
                 considerados"
                    .to_string(),
            ),
            Some(UnitCoverage::Chosen { years }) => {
                let missing: Vec<String> = (from.year()..=to.year())
                    .filter(|year| !years.contains(year))
                    .map(|year| year.to_string())
                    .collect();
                if missing.is_empty() {
                    return;
                }
                (
                    "court_unit_without_calendar",
                    format!(
                        "A unidade escolhida não tem feriados próprios cadastrados para {}: confira o calendário local",
                        missing.join(", ")
                    ),
                )
            }
        };
        let effect = if backward {
            "na contagem para trás, a data-limite calculada pode ficar MAIS TARDE que a real: na dúvida, cumpra antes"
        } else {
            "o prazo fatal pode sair mais cedo que o real"
        };
        push_warning(calculation, code, format!("{missing}, e {effect}."));
    }

    fn warn_records_specific(&self, calculation: &mut Calculation, from: Date, to: Date) {
        let skipped: Vec<String> = self
            .records_specific
            .iter()
            .filter(|e| e.intersects(from, to))
            .map(|e| {
                format!(
                    "{} ({} a {})",
                    e.title,
                    format_date_br(e.starts_on),
                    format_date_br(e.ends_on)
                )
            })
            .collect();
        if !skipped.is_empty() {
            push_warning(
                calculation,
                "court_calendar_records_specific",
                format!(
                    "Entradas do calendário restritas a autos eletrônicos ou físicos não foram aplicadas, porque o \
                     processo não indica o meio de tramitação: {}. Confira se alguma se aplica a este processo.",
                    skipped.join("; ")
                ),
            );
        }
    }
}

impl CourtCalendar {
    /// #98, item 6: say when an outage on a start or end day did not qualify, and when an end day was extended only
    /// under the "or" reading (Res. CNJ 185/2013 Art. 11) that Res. CNJ 455/2022 Art. 8º's "e" would not allow.
    fn outage_warnings(&self, calculation: &mut Calculation) {
        self.warn_outage_not_qualifying(calculation);
        self.warn_outage_extension_reading(calculation);
    }

    fn outages(&self) -> impl Iterator<Item = &LocalCalendarEntry> {
        self.entries
            .iter()
            .filter(|e| e.entry_type == CalendarEntryType::SystemUnavailability)
    }

    fn warn_outage_not_qualifying(&self, calculation: &mut Calculation) {
        let boundaries = [calculation.start_date, calculation.fatal_date];
        let ignored: Vec<String> = self
            .outages()
            .filter(|e| !e.takes_effect() && boundaries.iter().any(|day| e.covers(*day)))
            .map(|e| {
                format!(
                    "{} ({}: {})",
                    e.title,
                    format_date_br(e.starts_on),
                    e.outage.map(OutageDetails::describe_pt).unwrap_or_default()
                )
            })
            .collect();
        if !ignored.is_empty() {
            push_warning(
                calculation,
                "outage_not_qualifying",
                format!(
                    "Indisponibilidade que não prorroga o prazo: {}. Só prorroga se um ato do tribunal conceder a \
                     prorrogação, se passar de 60 minutos entre 6h e 23h ou se houver indisponibilidade entre 23h e 24h \
                     (Res. CNJ 185/2013, Art. 11; Res. CNJ 455/2022, Art. 8º).",
                    ignored.join("; ")
                ),
            );
        }
    }

    fn warn_outage_extension_reading(&self, calculation: &mut Calculation) {
        let last_counted = calculation
            .trail
            .iter()
            .rev()
            .find(|s| s.kind == StepKind::Counted)
            .map(|s| s.date);
        if let Some(end) = last_counted
            && end != calculation.fatal_date
            && self.outages().any(|e| e.outage_or_only() && e.covers(end))
        {
            let date = format_date_br(end);
            push_warning(
                calculation,
                "outage_extension_reading",
                format!(
                    "O vencimento foi prorrogado por indisponibilidade do sistema em {date} que se enquadra em apenas uma \
                     das hipóteses (mais de 60 minutos entre 6h e 23h, ou entre 23h e 24h), sem ato do tribunal. A \
                     Res. CNJ 185/2013, Art. 11, e a Lei 11.419/2006, Art. 10, §2º, admitem a prorrogação (\"ou\"); o \
                     texto original da Res. CNJ 455/2022, Art. 8º, usa \"e\". Por cautela, considere {date}."
                ),
            );
        }
    }
}

impl NonWorkingDays for CourtCalendar {
    fn non_working_reason(&self, court: &CourtRef, date: Date) -> Option<NonWorkingReason> {
        let national = NationalCalendar.non_working_reason(court, date);
        if national.as_ref().is_some_and(|reason| reason.kind.excludes_day()) {
            return national;
        }

        self.entries
            .iter()
            .filter(|entry| entry.covers(date) && entry.takes_effect())
            // On a tie (e.g. a court-wide holiday and a civil holiday of the unit), the civil one wins, so an
            // extrajudicial deadline is extended where the day is a civil holiday (Código Civil Art. 132 §1º).
            .min_by_key(|entry| (entry.entry_type.precedence(), !entry.civil_holiday))
            .map(|entry| {
                let label = if entry.kind() == NonWorkingKind::Holiday && entry.entry_type == CalendarEntryType::Holiday
                {
                    "feriado civil"
                } else {
                    entry.entry_type.label_pt()
                };
                NonWorkingReason::new(
                    entry.kind(),
                    format!("{label} — {}", entry.title),
                    entry.legal_basis.clone(),
                )
            })
            .or(national)
    }

    fn has_local_calendar(&self, _court: &CourtRef) -> bool {
        !self.covered_years.is_empty()
    }

    fn entry_refs(&self, _court: &CourtRef, from: Date, to: Date) -> Vec<CalendarEntryRef> {
        let refs: BTreeSet<CalendarEntryRef> = self
            .entries
            .iter()
            .filter(|entry| entry.intersects(from, to))
            .map(|entry| entry.entry_ref.clone())
            .collect();
        refs.into_iter().collect()
    }
}
