use super::*;

/// Inserts one revision row. Used for firm writes, seeding and imports. Records no outage details: an outage entry
/// inserted this way is treated as "a court act grants the extension" (#98).
#[allow(clippy::too_many_arguments)]
pub async fn insert_revision(
    entry_key: String,
    revision: i32,
    firm_id: Option<i64>,
    fields: EntryFields,
    status: CalendarEntryStatus,
    change_reason: Option<String>,
    created_by_id: Option<i64>,
    import: Option<(String, String)>,
) -> laravel::Result<CalendarEntry> {
    insert_revision_with_outage(
        entry_key,
        revision,
        firm_id,
        fields,
        OutageFields::default(),
        status,
        change_reason,
        created_by_id,
        import,
    )
    .await
}

/// Everything one revision insert needs, bundled so the row literal can live in its own function.
struct RevisionInsert {
    entry_key: String,
    revision: i32,
    firm_id: Option<i64>,
    fields: EntryFields,
    outage: OutageFields,
    status: CalendarEntryStatus,
    change_reason: Option<String>,
    created_by_id: Option<i64>,
    import: Option<(String, String)>,
}

/// [`insert_revision`] with outage details (#98). They are stored only for `system_unavailability` entries.
#[allow(clippy::too_many_arguments)]
pub async fn insert_revision_with_outage(
    entry_key: String,
    revision: i32,
    firm_id: Option<i64>,
    fields: EntryFields,
    outage: OutageFields,
    status: CalendarEntryStatus,
    change_reason: Option<String>,
    created_by_id: Option<i64>,
    import: Option<(String, String)>,
) -> laravel::Result<CalendarEntry> {
    insert_row(RevisionInsert {
        entry_key,
        revision,
        firm_id,
        fields,
        outage,
        status,
        change_reason,
        created_by_id,
        import,
    })
    .await
}

async fn insert_row(input: RevisionInsert) -> laravel::Result<CalendarEntry> {
    let (import_source, import_external_id) = input.import.unzip();
    let outage = if input.fields.entry_type == CalendarEntryType::SystemUnavailability {
        input.outage
    } else {
        OutageFields::default()
    };

    create!(CalendarEntry {
        entry_key: input.entry_key,
        revision: input.revision,
        firm_id: input.firm_id,
        scope: input.fields.scope,
        segment: input.fields.segment,
        court_id: input.fields.court_id,
        court_unit_id: input.fields.court_unit_id,
        applies_to: input.fields.applies_to,
        entry_type: input.fields.entry_type,
        starts_on: input.fields.starts_on,
        ends_on: input.fields.ends_on,
        starts_at: input.fields.starts_at,
        ends_at: input.fields.ends_at,
        title: input.fields.title,
        legal_basis: input.fields.legal_basis,
        source_url: input.fields.source_url,
        civil_holiday: (input.fields.entry_type == CalendarEntryType::Holiday && input.fields.civil_holiday)
            .then_some(true),
        status: input.status,
        change_reason: input.change_reason,
        created_by_id: input.created_by_id,
        import_source,
        import_external_id,
        outage_daytime_minutes: outage.daytime_minutes,
        outage_late_night: outage.late_night,
        outage_extension_granted: outage.extension_granted,
    })
    .await
}

pub(super) async fn log(entry: &CalendarEntry, firm_id: i64, actor: &User, action: &str) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor.id),
        action,
        Some("calendar_entry"),
        Some(entry.id),
        json!({
            "entry_key": entry.entry_key,
            "revision": entry.revision,
            "status": entry.status,
            "entry_type": entry.entry_type,
            "starts_on": entry.starts_on,
            "ends_on": entry.ends_on,
            "outage_daytime_minutes": entry.outage_daytime_minutes,
            "outage_late_night": entry.outage_late_night,
            "outage_extension_granted": entry.outage_extension_granted,
            "civil_holiday": entry.civil_holiday,
        }),
    )
    .await?;
    Ok(())
}

pub(super) fn str_uuid() -> String {
    laravel::str::uuid().to_string()
}

/// Suggestions the firm still has to decide on: global or its own, minus those it already approved or rejected.
pub async fn pending_suggestions(firm_id: i64) -> laravel::Result<Vec<CalendarEntry>> {
    let suggestions = CalendarEntry::query()
        .filter(CalendarEntry::is_current.eq(true) & CalendarEntry::status.eq(CalendarEntryStatus::Suggested))
        .filter(CalendarEntry::firm_id.is_null() | CalendarEntry::firm_id.eq(firm_id))
        .order_by(CalendarEntry::starts_on.asc())
        .order_by(CalendarEntry::id.asc())
        .get()
        .await?;

    let decided: HashSet<(String, String)> = CalendarEntry::query()
        .filter(CalendarEntry::firm_id.eq(firm_id) & CalendarEntry::import_source.is_not_null())
        .get()
        .await?
        .into_iter()
        .filter_map(|e| e.import_source.zip(e.import_external_id))
        .collect();

    Ok(suggestions
        .into_iter()
        .filter(|s| s.firm_id.is_some() || !decided.contains(&s.import_identity()))
        .collect())
}

/// Loads the per-court calendar for a firm's deadline (spike 0008 §7.5), so the engine itself stays pure.
///
/// Applies active, current entries that are global or the firm's own, whose scope matches the court, and that end on
/// or after `from`. Entries limited to electronic or physical records are reported but not applied. A missing unit
/// calendar is marked, so the calculation warns about it (#430).
pub async fn court_calendar(firm_id: i64, court: &CourtRef, from: Date) -> laravel::Result<CourtCalendar> {
    let court_row = Court::for_ref(court).await?;
    let units = match &court_row {
        Some(row) => CourtUnit::chain_for(row, court).await?,
        None => Vec::new(),
    };
    // Asked of the resolved chain, not of `court.unit`: an unknown unit resolves to none and applies no city day.
    let coverage = match &court_row {
        Some(row) => unit_coverage(firm_id, row.id, units.first().copied()).await?,
        None => None,
    };

    let rows = CalendarEntry::query()
        .filter(CalendarEntry::is_current.eq(true) & CalendarEntry::status.eq(CalendarEntryStatus::Active))
        .filter(CalendarEntry::firm_id.is_null() | CalendarEntry::firm_id.eq(firm_id))
        .filter(CalendarEntry::ends_on.ge(from))
        .filter(db::any(applicable_scopes(court, court_row.as_ref(), units)))
        .order_by(CalendarEntry::starts_on.asc())
        .order_by(CalendarEntry::id.asc())
        .get()
        .await?;

    let (applied, records_specific): (Vec<_>, Vec<_>) = rows.into_iter().partition(|e| e.applies_to == AppliesTo::All);

    let covered_years = load_covered_years(court_row.as_ref()).await?;

    Ok(
        CourtCalendar::new(applied.iter().map(local_entry).collect(), covered_years)
            .with_records_specific(records_specific.iter().map(local_entry).collect())
            .with_unit_coverage(coverage),
    )
}

/// The entry scopes that reach a court: national, its segment, its tribunal and the chosen unit's chain.
fn applicable_scopes(court: &CourtRef, court_row: Option<&Court>, units: Vec<i64>) -> Vec<db::Condition> {
    let mut scopes = vec![CalendarEntry::scope.eq(CalendarScope::National)];
    if let Some(segment) = court.segment {
        scopes.push(CalendarEntry::scope.eq(CalendarScope::Segment) & CalendarEntry::segment.eq(i32::from(segment)));
    }
    if let Some(row) = court_row {
        scopes.push(CalendarEntry::scope.eq(CalendarScope::Tribunal) & CalendarEntry::court_id.eq(row.id));
        if !units.is_empty() {
            scopes.push(CalendarEntry::scope.eq(CalendarScope::Unit) & CalendarEntry::court_unit_id.is_in(units));
        }
    }
    scopes
}

/// What the firm can see of the court's unit calendars. Only entries that are applied count, so one limited to
/// electronic or physical records covers nothing. A parent's days are not the chosen unit's: a subseção without entries
/// would otherwise pass as covered by its seção.
async fn unit_coverage(firm_id: i64, court_id: i64, chosen: Option<i64>) -> laravel::Result<Option<UnitCoverage>> {
    let applied = CalendarEntry::query()
        .filter(CalendarEntry::is_current.eq(true) & CalendarEntry::status.eq(CalendarEntryStatus::Active))
        .filter(CalendarEntry::firm_id.is_null() | CalendarEntry::firm_id.eq(firm_id))
        .filter(CalendarEntry::applies_to.eq(AppliesTo::All))
        .filter(CalendarEntry::scope.eq(CalendarScope::Unit) & CalendarEntry::court_id.eq(court_id));
    let Some(unit_id) = chosen else {
        return Ok((applied.count().await? > 0).then_some(UnitCoverage::NotChosen));
    };
    let own = applied.filter(CalendarEntry::court_unit_id.eq(unit_id)).get().await?;
    let years = own.iter().flat_map(|e| e.starts_on.year()..=e.ends_on.year()).collect();
    Ok(Some(UnitCoverage::Chosen { years }))
}

/// Years the court's calendar has been loaded for; a court without a row has none.
async fn load_covered_years(court_row: Option<&Court>) -> laravel::Result<Vec<i16>> {
    let Some(row) = court_row else {
        return Ok(Vec::new());
    };
    let years = CourtCalendarYear::query()
        .filter(CourtCalendarYear::court_id.eq(row.id))
        .get()
        .await?
        .into_iter()
        .filter_map(|y| i16::try_from(y.year).ok())
        .collect();
    Ok(years)
}

pub(super) fn local_entry(entry: &CalendarEntry) -> LocalCalendarEntry {
    LocalCalendarEntry {
        entry_ref: entry.entry_ref(),
        entry_type: entry.entry_type,
        starts_on: entry.starts_on,
        ends_on: entry.ends_on,
        title: entry.title.clone(),
        legal_basis: entry.legal_basis.clone(),
        outage: entry.outage_details(),
        civil_holiday: entry.is_civil_holiday(),
    }
}
