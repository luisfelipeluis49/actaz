//! Jurídico > Calendário forense (#25): per-court holidays and suspensions, with sources and revisions.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::calendar_entry::{
    AppliesTo, CalendarEntry, CalendarEntryStatus, CalendarScope, EntryFields, OutageFields, pending_suggestions,
};
use crate::models::court::{CourtOption, court_options};
use crate::models::{CalendarEntryPolicy, Court, CourtUnit, User};
use crate::support::deadlines::CalendarEntryType;
use crate::support::legal_notes::shown_citation;

pub const INDEX_PATH: &str = "/erp/juridico/calendario";
const TIMEZONE: &str = "America/Sao_Paulo";
const LOCAL_TIME: &str = "%H:%M";

#[laravel::query]
#[derive(Serialize)]
pub struct CalendarFilters {
    pub court_id: Option<i64>,
    pub year: Option<i16>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CalendarEntryInput {
    #[validate(required.message("Selecione o alcance."))]
    pub scope: CalendarScope,
    #[validate(
        min_value(1).message("O segmento deve estar entre 1 e 9."),
        max_value(9).message("O segmento deve estar entre 1 e 9.")
    )]
    pub segment: Option<i32>,
    pub court_id: Option<i64>,
    pub court_unit_id: Option<i64>,
    #[validate(required.message("Selecione a quais autos se aplica."))]
    pub applies_to: AppliesTo,
    #[validate(required.message("Selecione o tipo."))]
    pub entry_type: CalendarEntryType,
    #[validate(required.message("Informe a data inicial."))]
    pub starts_on: civil::Date,
    #[validate(required.message("Informe a data final."))]
    pub ends_on: civil::Date,
    #[validate(regex(r"\A\d{2}:\d{2}\z").message("Informe o horário no formato HH:MM."))]
    pub starts_time: Option<String>,
    #[validate(regex(r"\A\d{2}:\d{2}\z").message("Informe o horário no formato HH:MM."))]
    pub ends_time: Option<String>,
    #[validate(
        required.message("Informe a descrição."),
        max_length(500).message("Use no máximo :max caracteres.")
    )]
    pub title: String,
    #[validate(
        required.message("Informe o fundamento (ato, número e data)."),
        max_length(500).message("Use no máximo :max caracteres.")
    )]
    pub legal_basis: String,
    #[validate(
        required.message("Informe o link da fonte oficial (prova do feriado local, Art. 1.003 §6º CPC)."),
        url.message("Informe um endereço http(s) válido."),
        max_length(1000).message("Use no máximo :max caracteres.")
    )]
    pub source_url: String,
    #[validate(max_length(1000).message("Use no máximo :max caracteres."))]
    pub change_reason: Option<String>,
    /// System outages only (#98, item 6; Res. CNJ 185/2013 Art. 11): minutes between 06h and 23h (17 h at most).
    #[validate(
        min_value(0).message("Os minutos não podem ser negativos."),
        max_value(1020).message("Entre 6h e 23h há no máximo 1020 minutos.")
    )]
    pub outage_daytime_minutes: Option<i32>,
    /// System outages only: any outage between 23h and 24h.
    pub outage_late_night: Option<bool>,
    /// System outages only: a court act (portaria, certidão) grants the extension.
    pub outage_extension_granted: Option<bool>,
    /// Holidays only: also a state or municipal civil holiday (Código Civil Art. 132 §1º).
    pub civil_holiday: Option<bool>,
}

/// One current entry revision as listed on the calendar page.
#[derive(Serialize)]
pub struct EntryRow {
    pub id: i64,
    pub entry_key: String,
    pub revision: i32,
    pub is_global: bool,
    pub scope: CalendarScope,
    pub scope_label: String,
    pub segment: Option<i32>,
    pub court_id: Option<i64>,
    pub court_unit_id: Option<i64>,
    pub applies_to: AppliesTo,
    pub entry_type: CalendarEntryType,
    pub starts_on: civil::Date,
    pub ends_on: civil::Date,
    pub starts_time: Option<String>,
    pub ends_time: Option<String>,
    pub title: String,
    pub legal_basis: String,
    pub source_url: Option<String>,
    pub status: CalendarEntryStatus,
    pub change_reason: Option<String>,
    pub import_source: Option<String>,
    pub outage_daytime_minutes: Option<i32>,
    pub outage_late_night: Option<bool>,
    pub outage_extension_granted: Option<bool>,
    pub civil_holiday: bool,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<CalendarFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CalendarEntryPolicy::view_any, ctx.firm.id).await?;

    let year = filters.year.unwrap_or(laravel::now().in_tz(TIMEZONE)?.date().year());
    let entries = year_entries(ctx.firm.id, year, filters.court_id).await?;

    let courts = court_options().await?;
    let rows = entries
        .iter()
        .map(|e| entry_row(e, &courts))
        .collect::<laravel::Result<Vec<_>>>()?;
    let suggestions = pending_suggestions(ctx.firm.id).await?.len();
    let can_manage = CalendarEntryPolicy::create(&user, ctx.firm.id).await;

    Ok(inertia::render(
        "Erp/Law/Calendar/Index",
        props! {
            firm => ctx.firm,
            entries => rows,
            courts => courts,
            filters => CalendarFilters { court_id: filters.court_id, year: Some(year) },
            pending_suggestions => suggestions,
            can_manage => can_manage,
        },
    )
    .without_ssr())
}

/// Current entries of the year that apply to the firm, optionally narrowed to one court's calendar.
async fn year_entries(firm_id: i64, year: i16, court_id: Option<i64>) -> laravel::Result<Vec<CalendarEntry>> {
    let year_start = civil::Date::new(year, 1, 1).map_err(|_| laravel::abort(404))?;
    let year_end = civil::Date::new(year, 12, 31).map_err(|_| laravel::abort(404))?;
    let mut query = CalendarEntry::query()
        .filter(CalendarEntry::is_current.eq(true))
        .filter(CalendarEntry::status.is_in([CalendarEntryStatus::Active, CalendarEntryStatus::Revoked]))
        .filter(CalendarEntry::firm_id.is_null() | CalendarEntry::firm_id.eq(firm_id))
        .filter(CalendarEntry::starts_on.le(year_end) & CalendarEntry::ends_on.ge(year_start));
    if let Some(court_id) = court_id {
        let court = Court::find_or_fail(court_id).await?;
        query = query.filter(
            CalendarEntry::scope.eq(CalendarScope::National)
                | (CalendarEntry::scope.eq(CalendarScope::Segment) & CalendarEntry::segment.eq(court.segment))
                | CalendarEntry::court_id.eq(court.id),
        );
    }
    query
        .order_by(CalendarEntry::starts_on.asc())
        .order_by(CalendarEntry::id.asc())
        .limit(1000)
        .get()
        .await
}

pub async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CalendarEntryPolicy::create, ctx.firm.id).await?;

    render_form(ctx, "create", None, Vec::new()).await
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CalendarEntryInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CalendarEntryPolicy::create, ctx.firm.id).await?;

    let fields = entry_fields(&input).await?;
    CalendarEntry::create_for_firm_with_outage(ctx.firm.id, &user, fields, outage_fields(&input)).await?;

    Ok(Redirect::to(INDEX_PATH).with("status", "Entrada do calendário cadastrada."))
}

pub async fn edit(Authenticated(user): Authenticated<User>, Params(entry_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let entry = CalendarEntry::find_visible(ctx.firm.id, entry_id).await?;
    user.authorize(CalendarEntryPolicy::update, &entry).await?;

    let history = entry.history().await?;
    render_form(ctx, "edit", Some(entry), history).await
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(entry_id): Params<i64>,
    Valid(input): Valid<CalendarEntryInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let entry = CalendarEntry::find_visible(ctx.firm.id, entry_id).await?;
    user.authorize(CalendarEntryPolicy::update, &entry).await?;

    let reason = required_reason(input.change_reason.clone(), "change_reason")?;
    let fields = entry_fields(&input).await?;
    entry
        .revise_with_outage(&user, fields, outage_fields(&input), reason)
        .await?;

    Ok(Redirect::to(INDEX_PATH).with(
        "status",
        "Nova revisão registrada. Prazos afetados aguardam revisão em Prazos.",
    ))
}

/// Renders the shared entry form, used to create, revise and approve suggestions.
pub async fn render_form(
    ctx: FirmContext,
    mode: &str,
    entry: Option<CalendarEntry>,
    history: Vec<CalendarEntry>,
) -> laravel::Result<Page> {
    let courts = court_options().await?;
    let entry = entry.map(|e| entry_row(&e, &courts)).transpose()?;
    let history = history
        .iter()
        .map(|e| entry_row(e, &courts))
        .collect::<laravel::Result<Vec<_>>>()?;

    Ok(inertia::render(
        "Erp/Law/Calendar/Form",
        props! {
            firm => ctx.firm,
            mode => mode,
            entry => entry,
            history => history,
            courts => courts,
        },
    )
    .without_ssr())
}

pub fn entry_row(entry: &CalendarEntry, courts: &[CourtOption]) -> laravel::Result<EntryRow> {
    Ok(EntryRow {
        id: entry.id,
        entry_key: entry.entry_key.clone(),
        revision: entry.revision,
        is_global: entry.is_global(),
        scope: entry.scope,
        scope_label: scope_label(entry, courts),
        segment: entry.segment,
        court_id: entry.court_id,
        court_unit_id: entry.court_unit_id,
        applies_to: entry.applies_to,
        entry_type: entry.entry_type,
        starts_on: entry.starts_on,
        ends_on: entry.ends_on,
        starts_time: local_time(entry.starts_at)?,
        ends_time: local_time(entry.ends_at)?,
        title: entry.title.clone(),
        legal_basis: shown_citation(&entry.legal_basis),
        source_url: entry.source_url.clone(),
        status: entry.status,
        change_reason: entry.change_reason.clone(),
        import_source: entry.import_source.clone(),
        outage_daytime_minutes: entry.outage_daytime_minutes,
        outage_late_night: entry.outage_late_night,
        outage_extension_granted: entry.outage_extension_granted,
        civil_holiday: entry.is_civil_holiday(),
    })
}

fn scope_label(entry: &CalendarEntry, courts: &[CourtOption]) -> String {
    match entry.scope {
        CalendarScope::National => "Nacional".to_string(),
        CalendarScope::Segment => format!("Segmento J = {}", entry.segment.unwrap_or_default()),
        CalendarScope::Tribunal => courts
            .iter()
            .find(|c| Some(c.court_id) == entry.court_id && c.court_unit_id.is_none())
            .map_or_else(|| "Tribunal".to_string(), |c| c.label.clone()),
        CalendarScope::Unit => courts
            .iter()
            .find(|c| c.court_unit_id.is_some() && c.court_unit_id == entry.court_unit_id)
            .map_or_else(|| "Unidade".to_string(), |c| c.label.clone()),
    }
}

fn local_time(value: Option<Timestamp>) -> laravel::Result<Option<String>> {
    value
        .map(|ts| {
            let zoned = ts.in_tz(TIMEZONE)?;
            Ok(format!("{:02}:{:02}", zoned.hour(), zoned.minute()))
        })
        .transpose()
}

/// Validates the cross-field rules and resolves the court references to stored ids.
pub async fn entry_fields(input: &CalendarEntryInput) -> laravel::Result<EntryFields> {
    let mut errors = InvalidInput::new();
    if input.ends_on < input.starts_on {
        errors.add("ends_on", "A data final não pode ser anterior à inicial.");
    }
    let intraday = matches!(
        input.entry_type,
        CalendarEntryType::PartialHours | CalendarEntryType::SystemUnavailability
    );
    if intraday && input.starts_on != input.ends_on {
        errors.add(
            "ends_on",
            "Expediente reduzido e indisponibilidade valem para um único dia (Art. 224 §1º CPC): cadastre um dia por entrada.",
        );
    }

    let (segment, court_id, court_unit_id) = resolve_scope(input, &mut errors).await?;
    let (starts_at, ends_at) = validate_times(input, intraday, &mut errors)?;

    if !errors.is_empty() {
        return Err(errors.into());
    }

    Ok(EntryFields {
        scope: input.scope,
        segment,
        court_id,
        court_unit_id,
        applies_to: input.applies_to,
        entry_type: input.entry_type,
        starts_on: input.starts_on,
        ends_on: input.ends_on,
        starts_at: starts_at.filter(|_| intraday),
        ends_at: ends_at.filter(|_| intraday),
        title: input.title.trim().to_string(),
        legal_basis: input.legal_basis.trim().to_string(),
        source_url: Some(input.source_url.trim().to_string()),
        civil_holiday: input.entry_type == CalendarEntryType::Holiday && input.civil_holiday.unwrap_or(false),
    })
}

type ScopeIds = (Option<i32>, Option<i64>, Option<i64>);

/// The segment, court and unit a scope refers to; an unknown reference adds a field error instead.
async fn resolve_scope(input: &CalendarEntryInput, errors: &mut InvalidInput) -> laravel::Result<ScopeIds> {
    match input.scope {
        CalendarScope::National => Ok((None, None, None)),
        CalendarScope::Segment => Ok(resolve_segment(input, errors)),
        CalendarScope::Tribunal => resolve_court(input, errors).await,
        CalendarScope::Unit => resolve_unit(input, errors).await,
    }
}

fn resolve_segment(input: &CalendarEntryInput, errors: &mut InvalidInput) -> ScopeIds {
    if input.segment.is_none() {
        errors.add("segment", "Informe o segmento (J) do número CNJ.");
    }
    (input.segment, None, None)
}

async fn resolve_court(input: &CalendarEntryInput, errors: &mut InvalidInput) -> laravel::Result<ScopeIds> {
    if let Some(id) = input.court_id
        && Court::query().filter(Court::id.eq(id)).first().await?.is_some()
    {
        return Ok((None, Some(id), None));
    }
    errors.add("court_id", "Selecione o tribunal.");
    Ok((None, None, None))
}

async fn resolve_unit(input: &CalendarEntryInput, errors: &mut InvalidInput) -> laravel::Result<ScopeIds> {
    let unit = match input.court_unit_id {
        Some(id) => CourtUnit::query().filter(CourtUnit::id.eq(id)).first().await?,
        None => None,
    };
    if let Some(unit) = unit {
        return Ok((None, Some(unit.court_id), Some(unit.id)));
    }
    errors.add("court_unit_id", "Selecione a unidade (comarca, foro ou vara).");
    Ok((None, None, None))
}

/// The start and end times of an intraday entry, with the field errors for missing outage or time data.
fn validate_times(
    input: &CalendarEntryInput,
    intraday: bool,
    errors: &mut InvalidInput,
) -> laravel::Result<(Option<Timestamp>, Option<Timestamp>)> {
    let starts_at = parse_time(input.starts_on, input.starts_time.as_deref(), "starts_time", errors)?;
    let ends_at = parse_time(input.ends_on, input.ends_time.as_deref(), "ends_time", errors)?;
    if input.entry_type == CalendarEntryType::SystemUnavailability && input.outage_daytime_minutes.is_none() {
        errors.add(
            "outage_daytime_minutes",
            "Informe quantos minutos o sistema ficou indisponível entre 6h e 23h (0 se nenhum).",
        );
    }
    if intraday && starts_at.is_none() && ends_at.is_none() {
        errors.add(
            "starts_time",
            "Informe o horário de início ou de término do expediente ou da indisponibilidade.",
        );
    }
    Ok((starts_at, ends_at))
}

/// Outage details for a `system_unavailability` entry (#98, item 6); empty for every other type. Unchecked boxes are
/// recorded as `false`, so a new outage entry never falls back to the pre-#98 "extension granted" reading.
pub fn outage_fields(input: &CalendarEntryInput) -> OutageFields {
    if input.entry_type != CalendarEntryType::SystemUnavailability {
        return OutageFields::default();
    }
    OutageFields {
        daytime_minutes: Some(input.outage_daytime_minutes.unwrap_or(0)),
        late_night: Some(input.outage_late_night.unwrap_or(false)),
        extension_granted: Some(input.outage_extension_granted.unwrap_or(false)),
    }
}

fn parse_time(
    date: civil::Date,
    value: Option<&str>,
    field: &str,
    errors: &mut InvalidInput,
) -> laravel::Result<Option<Timestamp>> {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    match civil::Time::strptime(LOCAL_TIME, value) {
        Ok(time) => Ok(Some(date.to_datetime(time).in_tz(TIMEZONE)?.timestamp())),
        Err(_) => {
            errors.add(field, "Informe um horário válido.");
            Ok(None)
        }
    }
}

pub fn required_reason(value: Option<String>, field: &str) -> laravel::Result<String> {
    match value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
        Some(reason) => Ok(reason),
        None => {
            let mut errors = InvalidInput::new();
            errors.add(field, "Informe o motivo da alteração.");
            Err(errors.into())
        }
    }
}
