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
use super::{Calculation, DeadlineError, DeadlineRequest, calculate, format_date_br, push_warning};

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
            // Court-calendar holidays may be civil (state or municipal) or court-only; the engine treats them as
            // court-only for extrajudicial deadlines and warns (#98, item 2).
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

/// One active entry revision, already filtered for the court, firm and records medium.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalCalendarEntry {
    pub entry_ref: CalendarEntryRef,
    pub entry_type: CalendarEntryType,
    pub starts_on: Date,
    pub ends_on: Date,
    pub title: String,
    pub legal_basis: String,
}

impl LocalCalendarEntry {
    pub fn covers(&self, date: Date) -> bool {
        self.starts_on <= date && date <= self.ends_on
    }

    pub fn intersects(&self, from: Date, to: Date) -> bool {
        self.starts_on <= to && from <= self.ends_on
    }
}

/// Calendar for one court: national days from code, plus the court's (and firm's) entries.
#[derive(Clone, Debug, Default)]
pub struct CourtCalendar {
    entries: Vec<LocalCalendarEntry>,
    covered_years: BTreeSet<i16>,
    records_specific: Vec<LocalCalendarEntry>,
}

impl CourtCalendar {
    /// `covered_years` are the years whose court calendar is known to be complete (`court_calendar_years`).
    pub fn new(entries: Vec<LocalCalendarEntry>, covered_years: impl IntoIterator<Item = i16>) -> Self {
        Self {
            entries,
            covered_years: covered_years.into_iter().collect(),
            records_specific: Vec::new(),
        }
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
        let from = request.trigger_date.min(calculation.start_date);
        let to = calculation.fatal_date;

        if !self.covered_years.is_empty() {
            let missing: Vec<String> = (from.year()..=to.year())
                .filter(|year| !self.covered_years.contains(year))
                .map(|year| year.to_string())
                .collect();
            if !missing.is_empty() {
                push_warning(
                    calculation,
                    "court_calendar_year_missing",
                    format!(
                        "O calendário do tribunal não está completo para {}: feriados e suspensões locais desse \
                         período podem faltar, o que deixa a data calculada mais cedo que a real (direção \
                         conservadora).",
                        missing.join(", ")
                    ),
                );
            }
        }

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

impl NonWorkingDays for CourtCalendar {
    fn non_working_reason(&self, court: &CourtRef, date: Date) -> Option<NonWorkingReason> {
        let national = NationalCalendar.non_working_reason(court, date);
        if national.as_ref().is_some_and(|reason| reason.kind.excludes_day()) {
            return national;
        }

        self.entries
            .iter()
            .filter(|entry| entry.covers(date))
            .min_by_key(|entry| entry.entry_type.precedence())
            .map(|entry| {
                NonWorkingReason::new(
                    entry.entry_type.kind(),
                    format!("{} — {}", entry.entry_type.label_pt(), entry.title),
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
