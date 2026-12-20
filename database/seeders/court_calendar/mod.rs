//! Court calendar reference data (#25, #97, #102, #104):
//! - Complete 2026–2027 calendars: TJSP (8.26), TRF3 (4.03), TRT2 (5.02), STJ (3.00), TST (5.00).
//! - Higher courts with statutory/regimental acts: STF (1.00), TSE (6.00), STM (7.00).
//! - Additional regional/state courts: TJRJ (8.19), TJMG (8.13), TJRS (8.21), TRF1 (4.01), TRF2 (4.02),
//!   TRF4 (4.04), TRT1 (5.01), TRT3 (5.03), TRT4 (5.04), TRT15 (5.15).
//! - Municipal civil holidays outside São Paulo capital (TRT2 and TJSP) and fórum-level units (#81 I9).
//!
//! Idempotent: courts are matched by `J.TR`, units by external code, entries by `(import_source = "seed", key)`.
//! Existing rows are never updated in place. A seed that carries a `revision_reason` and differs from the stored
//! current revision gets a new revision (append-only, ADR 0012).
//! Dates the engine already applies by statute (national holidays, Lei 5.010/1966 Art. 62 for J = 4 and higher
//! courts, and the Art. 220 CPC window) are not duplicated. Sources: docs/domain/court-calendar.md §8.

mod higher_courts;
mod municipalities;
mod regional_courts;
mod sp_core;

use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::models::calendar_entry::{
    AppliesTo, CalendarEntry, CalendarEntryStatus, CalendarScope, EntryFields, insert_revision,
};
use crate::models::court::{Court, CourtCalendarYear, CourtUnit, DEFAULT_TIME_ZONE};
use crate::models::deadline_review::recalculate_for_entry_change;
use crate::support::deadlines::CalendarEntryType;

pub const SEED_SOURCE: &str = "seed";

const CIVIL_HOLIDAY_REVISION: &str = "Marcado como feriado civil (estadual ou municipal), que prorroga prazos materiais extrajudiciais (Código Civil, Art. 132, §1º)";

pub async fn seed() -> laravel::Result<()> {
    let (tjsp, trt2) = sp_core::seed().await?;
    higher_courts::seed().await?;
    regional_courts::seed().await?;
    municipalities::seed(&tjsp, &trt2).await?;
    Ok(())
}

pub(super) struct Seed {
    pub key: String,
    pub status: CalendarEntryStatus,
    pub fields: EntryFields,
    /// When set, a stored current revision that differs from this seed gets a new revision with this reason.
    pub revision_reason: Option<&'static str>,
}

impl Seed {
    pub(super) fn with_civil_holiday(mut self) -> Self {
        self.fields.civil_holiday = true;
        self
    }

    pub(super) fn with_revision_reason(mut self, reason: &'static str) -> Self {
        self.revision_reason = Some(reason);
        self
    }
}

pub(super) async fn court(
    segment: i32,
    tribunal_code: i32,
    acronym: &str,
    name: &str,
    state: Option<&str>,
) -> laravel::Result<Court> {
    // Every seeded court sits in a city on Brasília time (#103, G1). A row without a zone gets it; one set by hand stays.
    let time_zone = Some(DEFAULT_TIME_ZONE.to_string());
    if let Some(mut existing) = Court::query()
        .filter(Court::segment.eq(segment) & Court::tribunal_code.eq(tribunal_code))
        .first()
        .await?
    {
        if existing.time_zone.is_none() {
            update!(existing { time_zone: time_zone }).await?;
        }
        return Ok(existing);
    }

    create!(Court {
        segment,
        tribunal_code,
        acronym: acronym.to_string(),
        name: name.to_string(),
        state: state.map(ToString::to_string),
        time_zone: time_zone,
    })
    .await
}

pub(super) async fn unit(
    court: &Court,
    parent_id: Option<i64>,
    kind: &str,
    name: &str,
    external_code: &str,
) -> laravel::Result<CourtUnit> {
    let time_zone = unit_time_zone(external_code).map(ToString::to_string);
    if let Some(mut existing) = CourtUnit::query()
        .filter(CourtUnit::court_id.eq(court.id) & CourtUnit::external_code.eq(external_code))
        .first()
        .await?
    {
        if existing.time_zone.is_none() && time_zone.is_some() {
            update!(existing { time_zone: time_zone }).await?;
        }
        return Ok(existing);
    }

    create!(CourtUnit {
        court_id: court.id,
        parent_id,
        kind: kind.to_string(),
        name: name.to_string(),
        external_code: Some(external_code.to_string()),
        time_zone: time_zone,
    })
    .await
}

/// Units whose local time differs from their court's (#103, G1; CPC Art. 213 parágrafo único): the TRF3's Turma
/// Regional in Campo Grande (MS) is on UTC−4 with no daylight saving time.
fn unit_time_zone(external_code: &str) -> Option<&'static str> {
    match external_code {
        "trf3-turma-ms" => Some("America/Campo_Grande"),
        _ => None,
    }
}

pub(super) async fn calendar_year(court: &Court, year: i32, legal_basis: &str) -> laravel::Result<()> {
    let exists = CourtCalendarYear::query()
        .filter(CourtCalendarYear::court_id.eq(court.id) & CourtCalendarYear::year.eq(year))
        .first()
        .await?;
    if exists.is_none() {
        create!(CourtCalendarYear {
            court_id: court.id,
            year,
            legal_basis: legal_basis.to_string(),
        })
        .await?;
    }
    Ok(())
}

pub(super) async fn entry(seed: Seed) -> laravel::Result<()> {
    let current = CalendarEntry::query()
        .filter(CalendarEntry::firm_id.is_null() & CalendarEntry::import_source.eq(SEED_SOURCE))
        .filter(CalendarEntry::import_external_id.eq(seed.key.as_str()) & CalendarEntry::is_current.eq(true))
        .first()
        .await?;

    if let Some(current) = current {
        return match seed.revision_reason {
            Some(reason) if current.fields() != seed.fields || current.status != seed.status => {
                revise(current, seed, reason).await
            }
            // Databases seeded before the civil-holiday flag existed get a new revision that marks it.
            _ if current.fields().civil_holiday != seed.fields.civil_holiday => {
                revise(current, seed, CIVIL_HOLIDAY_REVISION).await
            }
            _ => Ok(()),
        };
    }

    let created = insert_revision(
        laravel::str::uuid().to_string(),
        1,
        None,
        seed.fields,
        seed.status,
        None,
        None,
        Some((SEED_SOURCE.to_string(), seed.key)),
    )
    .await?;

    // A new global entry can change open deadlines; they get a pending review, never a silent change.
    recalculate_for_entry_change(None, &created, None).await?;

    Ok(())
}

/// Appends a revision to a seeded global entry (the previous row only loses `is_current`), then flags deadlines.
async fn revise(current: CalendarEntry, seed: Seed, reason: &str) -> laravel::Result<()> {
    let previous_id = current.id;
    let key = current.entry_key.clone();
    let revision = current.revision + 1;
    let import = (SEED_SOURCE.to_string(), seed.key);
    let (fields, status, reason) = (seed.fields, seed.status, reason.to_string());

    let created = db::transaction(async move |_| {
        let mut previous = CalendarEntry::find_or_fail(previous_id).await?;
        if !previous.is_current {
            return Err(laravel::abort(409));
        }
        update!(previous { is_current: false }).await?;

        insert_revision(key, revision, None, fields, status, Some(reason), None, Some(import)).await
    })
    .await?;

    recalculate_for_entry_change(Some(&current), &created, None).await?;

    Ok(())
}

pub(super) fn d(s: &str) -> Date {
    s.parse().expect("valid seed date")
}

pub(super) fn ts(s: &str) -> Timestamp {
    s.parse().expect("valid seed timestamp")
}

#[allow(clippy::too_many_arguments)]
pub(super) fn tribunal(
    court: &Court,
    key: impl Into<String>,
    status: CalendarEntryStatus,
    entry_type: CalendarEntryType,
    from: &str,
    to: &str,
    title: &str,
    legal_basis: &str,
    source_url: &str,
) -> Seed {
    let key = key.into();
    let civil_holiday = is_civil_holiday_key(&key);
    Seed {
        key,
        status,
        fields: EntryFields {
            scope: CalendarScope::Tribunal,
            segment: None,
            court_id: Some(court.id),
            court_unit_id: None,
            applies_to: AppliesTo::All,
            entry_type,
            starts_on: d(from),
            ends_on: d(to),
            starts_at: None,
            ends_at: None,
            title: title.to_string(),
            legal_basis: legal_basis.to_string(),
            source_url: Some(source_url.to_string()),
            civil_holiday,
        },
        revision_reason: None,
    }
}

/// A seed limited to one unit (and its descendants) of the court.
#[allow(clippy::too_many_arguments)]
pub(super) fn unit_entry(
    court: &Court,
    unit: &CourtUnit,
    key: impl Into<String>,
    status: CalendarEntryStatus,
    entry_type: CalendarEntryType,
    on: &str,
    title: &str,
    legal_basis: &str,
    source_url: &str,
) -> Seed {
    let mut seed = tribunal(court, key, status, entry_type, on, on, title, legal_basis, source_url);
    seed.fields.scope = CalendarScope::Unit;
    seed.fields.court_unit_id = Some(unit.id);
    seed
}

/// Seeded holidays that are also civil holidays, so they extend extrajudicial substantive deadlines (Código Civil
/// Art. 132 §1º; owner decision 2026-12-03).
fn is_civil_holiday_key(key: &str) -> bool {
    key.ends_with("-data-magna")
        || key.ends_with("-sp-aniversario")
        || key.ends_with("-sp-corpus-christi")
        || key.ends_with("-sp-sexta-paixao")
        || key.ends_with("-09-07")
}
