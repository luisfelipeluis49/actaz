use std::collections::BTreeMap;

use laravel::time::ToSpan;
use laravel::time::civil::{Date, Weekday};
use serde::{Deserialize, Serialize};

use super::court_calendar::CalendarEntryRef;

/// A court identified by the CNJ unique number segments `J.TR` (Res. CNJ 65/2008), e.g. `8.26` (TJSP), `4.03` (TRF3).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CourtRef {
    pub segment: Option<u8>,
    pub tribunal: Option<u8>,
    /// Optional court unit (comarca/foro/vara) identifier from the per-court calendar (#25), as in `8.26/0100`.
    pub unit: Option<String>,
}

/// CNJ segment `J = 4`: Justiça Federal (Res. CNJ 65/2008).
const FEDERAL_JUSTICE_SEGMENT: u8 = 4;
/// CNJ segment `J = 5`: Justiça do Trabalho, the labour courts, the TRTs and the TST (Res. CNJ 65/2008).
const LABOUR_JUSTICE_SEGMENT: u8 = 5;
/// CNJ segment `J = 3`: Superior Tribunal de Justiça (Res. CNJ 65/2008).
const STJ_SEGMENT: u8 = 3;
/// CNJ segment `J = 1`: Supremo Tribunal Federal.
const STF_SEGMENT: u8 = 1;
/// CNJ segments `J = 5, 6, 7` (Trabalho, Eleitoral, Militar da União): with `TR = 00` they are the TST, TSE and STM.
const HIGHER_COURT_SEGMENTS_WITH_TR_00: [u8; 3] = [5, 6, 7];

impl CourtRef {
    pub fn unknown() -> Self {
        Self::default()
    }

    pub fn new(segment: u8, tribunal: u8) -> Self {
        Self {
            segment: Some(segment),
            tribunal: Some(tribunal),
            unit: None,
        }
    }

    /// Parses `J.TR` (`8.26`), `J.TR/unit` (`8.26/0100`) or a full CNJ number (`NNNNNNN-DD.AAAA.J.TR.OOOO`).
    pub fn parse(input: &str) -> Option<Self> {
        let (court, unit) = match input.trim().split_once('/') {
            Some((court, unit)) => (court, Some(unit)),
            None => (input.trim(), None),
        };
        let unit = match unit {
            Some(unit)
                if unit.is_empty()
                    || unit.len() > 20
                    || !unit.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') =>
            {
                return None;
            }
            unit => unit.map(ToString::to_string),
        };

        let parts: Vec<&str> = court.split('.').collect();
        let (segment, tribunal) = match parts.as_slice() {
            [segment, tribunal] => (*segment, *tribunal),
            [_, _, segment, tribunal, _] => (*segment, *tribunal),
            _ => return None,
        };

        if segment.len() != 1 || tribunal.len() != 2 {
            return None;
        }

        let segment: u8 = segment.parse().ok()?;
        let tribunal: u8 = tribunal.parse().ok()?;
        if !(1..=9).contains(&segment) || (unit.is_some() && parts.len() != 2) {
            return None;
        }

        Some(Self {
            unit,
            ..Self::new(segment, tribunal)
        })
    }

    pub fn code(&self) -> Option<String> {
        let court = format!("{}.{:02}", self.segment?, self.tribunal?);
        Some(match &self.unit {
            Some(unit) => format!("{court}/{unit}"),
            None => court,
        })
    }

    /// The same `J.TR`, whatever the unit.
    pub fn same_tribunal(&self, other: &Self) -> bool {
        self.segment.is_some() && self.segment == other.segment && self.tribunal == other.tribunal
    }

    /// CNJ segment `J = 5` (Justiça do Trabalho, Res. CNJ 65/2008), where the CLT rules the deadlines (#429).
    pub fn is_labour_justice(&self) -> bool {
        self.segment == Some(LABOUR_JUSTICE_SEGMENT)
    }

    /// CNJ segment `J = 4` (Justiça Federal, Res. CNJ 65/2008).
    pub fn is_federal_justice(&self) -> bool {
        self.segment == Some(FEDERAL_JUSTICE_SEGMENT)
    }

    /// Whether the Lei 5.010/1966 Art. 62 holidays apply: "Além dos fixados em lei, serão feriados na Justiça Federal,
    /// inclusive nos Tribunais Superiores". That is the Justiça Federal (J = 4), the STJ (J = 3) and the TST, TSE and
    /// STM (J = 5, 6, 7 with TR = 00) since rule version `2026-12-03.3` (#98), and the STF (J = 1) since `2026-12-04.7`
    /// (#81 round 2, H4: STF civil deadlines skip "feriados nacionais e art. 62 da Lei 5.010/66"). The regional
    /// labour, electoral and military courts are not "Tribunais Superiores".
    /// TODO(legal): whether Art. 62 also binds the regional labour courts (court-calendar.md L2).
    pub fn observes_federal_justice_holidays(&self) -> bool {
        match (self.segment, self.tribunal) {
            (Some(FEDERAL_JUSTICE_SEGMENT | STJ_SEGMENT | STF_SEGMENT), _) => true,
            (Some(segment), Some(0)) => HIGHER_COURT_SEGMENTS_WITH_TR_00.contains(&segment),
            _ => false,
        }
    }

    /// Whether the court is the STF or one of the "Tribunais Superiores" of Lei 5.010/1966 Art. 62 (STJ, TST, TSE, STM).
    pub fn is_higher_court(&self) -> bool {
        self.observes_federal_justice_holidays() && !self.is_federal_justice()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NonWorkingKind {
    /// Saturday or Sunday (Art. 216 CPC).
    Weekend,
    /// Civil holiday declared by law for everyone, as the engine knows it: the national holidays in code (Art. 216 CPC;
    /// Lei 662/1949). It extends extrajudicial substantive deadlines (Código Civil Art. 132 §1º).
    Holiday,
    /// Holiday that the engine only knows to bind the courts: Lei 5.010/1966 Art. 62 days and court-calendar holidays
    /// and recesses (#25). Same effect as `Holiday` on procedural deadlines (Art. 216 CPC), but it never extends an
    /// extrajudicial substantive deadline (#98, item 2). A court-calendar holiday can also be a state or municipal
    /// civil holiday; the engine cannot tell, so it warns instead (earlier date).
    CourtHoliday,
    /// A day without forensic business, e.g. a court closure (Art. 216 CPC).
    NoForensicBusiness,
    /// Court-ordered suspension of deadlines while the court still works (counting stops, publication does not).
    /// TODO(legal): confirm suspensions do not move the Art. 224 §2º publication date, as with the Art. 220 recess.
    DeadlineSuspension,
    /// Court opened late or closed early (Art. 224 §1º CPC): counted mid-period, but never a start or end day.
    PartialHours,
    /// Electronic communication unavailable (Art. 224 §1º CPC): same treatment as `PartialHours`.
    SystemUnavailable,
}

impl NonWorkingKind {
    /// Not a business day (dia útil): excluded from counting and from "first business day" lookups (Arts. 216, 219 CPC).
    pub fn excludes_day(self) -> bool {
        matches!(
            self,
            Self::Weekend | Self::Holiday | Self::CourtHoliday | Self::NoForensicBusiness
        )
    }

    /// A weekend or a civil holiday: the only days that extend an extrajudicial substantive deadline (Código Civil
    /// Art. 132 §1º; #98, item 2).
    pub fn is_civil_non_working(self) -> bool {
        matches!(self, Self::Weekend | Self::Holiday)
    }

    /// Not counted in the course of a procedural deadline (non-business days plus court suspensions).
    pub fn stops_counting(self) -> bool {
        self.excludes_day() || self == Self::DeadlineSuspension
    }

    /// A day that is a business day but cannot be a start or end day (Art. 224 §1º CPC).
    /// TODO(legal): confirm such a day still counts when it falls in the middle of the period.
    pub fn postpones_boundary(self) -> bool {
        matches!(self, Self::PartialHours | Self::SystemUnavailable)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NonWorkingReason {
    pub kind: NonWorkingKind,
    pub description: String,
    pub legal_basis: String,
}

impl NonWorkingReason {
    pub fn new(kind: NonWorkingKind, description: impl Into<String>, legal_basis: impl Into<String>) -> Self {
        Self {
            kind,
            description: description.into(),
            legal_basis: legal_basis.into(),
        }
    }
}

/// Source of non-working days per court. The Art. 220 CPC recess is applied by the engine, not by calendars.
///
/// The database-backed per-court implementation is [`super::CourtCalendar`] (#25); it delegates national days to
/// [`NationalCalendar`].
pub trait NonWorkingDays {
    fn non_working_reason(&self, court: &CourtRef, date: Date) -> Option<NonWorkingReason>;

    /// Whether local (state, municipal, court-specific) holidays and suspensions are configured for this court.
    fn has_local_calendar(&self, _court: &CourtRef) -> bool {
        false
    }

    /// Calendar entry revisions in force between `from` and `to`, recorded in the calculation for audit (#25).
    fn entry_refs(&self, _court: &CourtRef, _from: Date, _to: Date) -> Vec<CalendarEntryRef> {
        Vec::new()
    }
}

/// Production calendar: weekends, national holidays, and the Lei 5.010/1966 Art. 62 holidays of the Justiça Federal
/// and the higher courts ([`CourtRef::observes_federal_justice_holidays`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct NationalCalendar;

impl NonWorkingDays for NationalCalendar {
    fn non_working_reason(&self, court: &CourtRef, date: Date) -> Option<NonWorkingReason> {
        if let Some(reason) = national_holiday(date) {
            return Some(reason);
        }

        if court.observes_federal_justice_holidays()
            && let Some(reason) = federal_justice_holiday(court, date)
        {
            return Some(reason);
        }

        weekend(date)
    }
}

/// Art. 220 CPC: "Suspende-se o curso do prazo processual nos dias compreendidos entre 20 de dezembro e 20 de janeiro, inclusive."
pub fn is_in_recess(date: Date) -> bool {
    (date.month() == 12 && date.day() >= 20) || (date.month() == 1 && date.day() <= 20)
}

/// Gregorian Easter Sunday (anonymous Gregorian algorithm / Meeus–Jones–Butcher).
pub fn easter_sunday(year: i16) -> Date {
    let y = i32::from(year);
    let a = y % 19;
    let b = y / 100;
    let c = y % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;

    Date::new(year, month as i8, day as i8).expect("Easter is always a valid date")
}

/// Saturday or Sunday, whatever else the calendar says about the day (an Art. 62 day can mask a weekend).
pub(crate) fn is_weekend(date: Date) -> bool {
    matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday)
}

fn weekend(date: Date) -> Option<NonWorkingReason> {
    let label = match date.weekday() {
        Weekday::Saturday => "sábado",
        Weekday::Sunday => "domingo",
        _ => return None,
    };

    Some(NonWorkingReason::new(NonWorkingKind::Weekend, label, "Art. 216 CPC"))
}

/// Lei 662/1949, Art. 1º (redação da Lei 10.607/2002); Lei 6.802/1980; Lei 14.759/2023.
fn national_holiday(date: Date) -> Option<NonWorkingReason> {
    const LEI_662: &str = "Lei 662/1949, Art. 1º (redação da Lei 10.607/2002)";

    let (name, basis) = match (date.month(), date.day()) {
        (1, 1) => ("Confraternização Universal", LEI_662),
        (4, 21) => ("Tiradentes", LEI_662),
        (5, 1) => ("Dia do Trabalho", LEI_662),
        (9, 7) => ("Independência do Brasil", LEI_662),
        (10, 12) => ("Nossa Senhora Aparecida", "Lei 6.802/1980, Art. 1º"),
        (11, 2) => ("Finados", LEI_662),
        (11, 15) => ("Proclamação da República", LEI_662),
        // Lei 14.759/2023 took effect on publication (DOU 22/12/2023), so the first 20/11 holiday is in 2024.
        (11, 20) if date.year() >= 2024 => (
            "Dia Nacional de Zumbi e da Consciência Negra",
            "Lei 14.759/2023, Art. 1º",
        ),
        (12, 25) => ("Natal", LEI_662),
        _ => return None,
    };

    Some(NonWorkingReason::new(
        NonWorkingKind::Holiday,
        format!("feriado nacional — {name}"),
        basis,
    ))
}

/// Lei 5.010/1966, Art. 62 (inciso IV com redação da Lei 6.741/1979).
fn federal_justice_holiday(court: &CourtRef, date: Date) -> Option<NonWorkingReason> {
    let (month, day) = (date.month(), date.day());
    let label = if court.is_higher_court() {
        "feriado forense (Lei 5.010/1966, Art. 62, inclusive nos Tribunais Superiores)"
    } else {
        "feriado da Justiça Federal"
    };

    if (month == 12 && day >= 20) || (month == 1 && day <= 6) {
        return Some(federal(
            &format!("{label} — 20/12 a 06/01"),
            "Lei 5.010/1966, Art. 62, I",
        ));
    }

    let easter = easter_sunday(date.year());
    let offset = (date - easter).get_days();
    if (-4..=0).contains(&offset) {
        return Some(federal(
            &format!("{label} — Semana Santa"),
            "Lei 5.010/1966, Art. 62, II",
        ));
    }
    if offset == -48 || offset == -47 {
        return Some(federal(&format!("{label} — Carnaval"), "Lei 5.010/1966, Art. 62, III"));
    }

    let name = match (month, day) {
        (8, 11) => "Criação dos cursos jurídicos (11/08)",
        (11, 1) => "Todos os Santos (01/11)",
        (11, 2) => "Finados (02/11)",
        (12, 8) => "Dia da Justiça (08/12)",
        _ => return None,
    };

    Some(federal(
        &format!("{label} — {name}"),
        "Lei 5.010/1966, Art. 62, IV (redação da Lei 6.741/1979)",
    ))
}

fn federal(description: &str, basis: &str) -> NonWorkingReason {
    NonWorkingReason::new(NonWorkingKind::CourtHoliday, description, basis)
}

/// In-memory calendar for tests and previews: an optional base calendar plus explicit entries.
#[derive(Clone, Debug, Default)]
pub struct FixtureCalendar {
    use_national: bool,
    weekends: bool,
    local_calendar: bool,
    entries: BTreeMap<Date, NonWorkingReason>,
}

impl FixtureCalendar {
    /// Only weekends are non-working; useful for isolating a single rule.
    pub fn weekends_only() -> Self {
        Self {
            weekends: true,
            ..Self::default()
        }
    }

    /// National calendar plus the entries added with [`FixtureCalendar::with`].
    pub fn national() -> Self {
        Self {
            use_national: true,
            weekends: true,
            ..Self::default()
        }
    }

    pub fn with(mut self, date: Date, kind: NonWorkingKind, description: &str) -> Self {
        self.entries
            .insert(date, NonWorkingReason::new(kind, description, "calendário de teste"));
        self
    }

    pub fn with_range(mut self, from: Date, to: Date, kind: NonWorkingKind, description: &str) -> Self {
        let mut date = from;
        while date <= to {
            self.entries
                .insert(date, NonWorkingReason::new(kind, description, "calendário de teste"));
            date = date.checked_add(1.day()).expect("fixture range within supported dates");
        }
        self
    }

    /// Marks the calendar as covering local holidays, which removes the "calendar not configured" warning.
    pub fn with_local_calendar(mut self) -> Self {
        self.local_calendar = true;
        self
    }
}

impl NonWorkingDays for FixtureCalendar {
    fn non_working_reason(&self, court: &CourtRef, date: Date) -> Option<NonWorkingReason> {
        if let Some(entry) = self.entries.get(&date) {
            return Some(entry.clone());
        }
        if self.use_national {
            return NationalCalendar.non_working_reason(court, date);
        }
        if self.weekends {
            return weekend(date);
        }
        None
    }

    fn has_local_calendar(&self, _court: &CourtRef) -> bool {
        self.local_calendar
    }
}
