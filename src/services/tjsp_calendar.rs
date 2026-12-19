//! TJSP holiday and suspension importer (#25, spike 0008 §2.1).
//!
//! Calls TJSP's undocumented "Expediente Forense" JSON endpoints and stores each row as a **global suggestion**:
//! nothing is applied to deadlines until a user with `law.calendar.manage` approves it for their firm (owner decision,
//! ADR 0012). Rows are deduplicated by a normalized key, and the 07–20/01 Art. 220 CPC / Res. CNJ 244/2016
//! deadline suspension is dropped because the engine already applies it.

use std::collections::HashSet;

use laravel::http::client;
use laravel::time::civil::Date;
use serde::Deserialize;

use crate::config::services::TjspCalendar;
use crate::models::calendar_entry::{
    AppliesTo, CalendarEntry, CalendarEntryStatus, CalendarScope, EntryFields, insert_revision,
};
use crate::models::court::{Court, CourtUnit};
use crate::support::deadlines::{CalendarEntryType, CourtRef};

pub const IMPORT_SOURCE: &str = "tjsp_json";
pub const BASE_URL: &str = "https://www.tjsp.jus.br";
const FEED_PAGE: &str = "https://www.tjsp.jus.br/CanaisComunicacao/Feriados/ExpedienteForense";

#[derive(Debug, Deserialize)]
struct Municipality {
    #[serde(rename = "Codigo")]
    code: i64,
    #[serde(rename = "Descricao")]
    name: String,
}

#[derive(Debug, Deserialize)]
struct Envelope {
    #[serde(default)]
    data: Vec<Row>,
}

/// One feed row. `DataFeriado`/`DataInicial` are .NET `/Date(ms)/` values at 03:00 UTC; the importer reads only the
/// `Data` text (`dd/MM/yyyy` or `dd/MM/yyyy a dd/MM/yyyy`), as spike 0008 recommends.
#[derive(Debug, Deserialize)]
struct Row {
    #[serde(rename = "Descricao", default)]
    description: String,
    #[serde(rename = "Data", default)]
    date: String,
    #[serde(rename = "DJE", default)]
    dje: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedKind {
    Holidays,
    Suspensions,
}

impl FeedKind {
    fn path(self) -> &'static str {
        match self {
            Self::Holidays => "/CanaisComunicacao/Feriados/PesquisarFeriados",
            Self::Suspensions => "/CanaisComunicacao/Feriados/PesquisarSuspensoes",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Holidays => "feriado",
            Self::Suspensions => "suspensao",
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub created: usize,
    pub duplicates: usize,
    pub art_220_dropped: usize,
    pub unparseable: usize,
}

/// Imports the given years for every configured municipality. Does nothing unless the import is enabled.
pub async fn import(config: &TjspCalendar, years: &[i16]) -> laravel::Result<ImportReport> {
    let mut report = ImportReport::default();
    if !config.enabled {
        return Ok(report);
    }
    let Some(tjsp) = Court::for_ref(&CourtRef::new(8, 26)).await? else {
        return Ok(report);
    };

    let mut seen = HashSet::new();
    for name in config.municipality_names() {
        let Some(municipality) = find_municipality(&name).await? else {
            continue;
        };
        let comarca = CourtUnit::find_or_create_comarca(
            &tjsp,
            &format!("Comarca de {}", municipality.name),
            &municipality.code.to_string(),
        )
        .await?;
        for year in years {
            import_year(*year, &municipality, (&tjsp, &comarca), &mut seen, &mut report).await?;
        }
    }

    Ok(report)
}

async fn import_year(
    year: i16,
    municipality: &Municipality,
    (tjsp, comarca): (&Court, &CourtUnit),
    seen: &mut HashSet<String>,
    report: &mut ImportReport,
) -> laravel::Result<()> {
    for kind in [FeedKind::Holidays, FeedKind::Suspensions] {
        for row in fetch(kind, municipality, year).await? {
            store(kind, &row, municipality, tjsp, comarca, seen, report).await?;
        }
    }
    Ok(())
}

async fn find_municipality(name: &str) -> laravel::Result<Option<Municipality>> {
    let found: Vec<Municipality> = client::post(format!("{BASE_URL}/AutoComplete/ListarMunicipios"))
        .form([("texto", name)])
        .ensure_successful()
        .await?
        .json()?;

    let wanted = normalize(name);
    Ok(found.into_iter().find(|m| normalize(&m.name) == wanted))
}

async fn fetch(kind: FeedKind, municipality: &Municipality, year: i16) -> laravel::Result<Vec<Row>> {
    let envelope: Envelope = client::get(format!("{BASE_URL}{}", kind.path()))
        .query([
            ("nomeMunicipio", municipality.name.clone()),
            ("codigoMunicipio", municipality.code.to_string()),
            ("ano", year.to_string()),
        ])
        .ensure_successful()
        .await?
        .json()?;
    Ok(envelope.data)
}

/// A feed row that passed the filters and is worth a suggestion.
struct NewRow {
    scope: CalendarScope,
    court_id: Option<i64>,
    court_unit_id: Option<i64>,
    starts_on: Date,
    ends_on: Date,
    text: String,
    external_id: String,
}

async fn store(
    kind: FeedKind,
    row: &Row,
    municipality: &Municipality,
    tjsp: &Court,
    comarca: &CourtUnit,
    seen: &mut HashSet<String>,
    report: &mut ImportReport,
) -> laravel::Result<()> {
    let Some(new_row) = screen_row(kind, row, municipality, (tjsp, comarca), seen, report).await? else {
        return Ok(());
    };
    insert_suggestion(kind, row, municipality, new_row).await?;
    report.created += 1;
    Ok(())
}

/// Counts and skips rows that cannot be parsed, are Art. 220 windows, were imported, or are already covered.
async fn screen_row(
    kind: FeedKind,
    row: &Row,
    municipality: &Municipality,
    (tjsp, comarca): (&Court, &CourtUnit),
    seen: &mut HashSet<String>,
    report: &mut ImportReport,
) -> laravel::Result<Option<NewRow>> {
    let Some((starts_on, ends_on)) = parse_date_range(&row.date) else {
        report.unparseable += 1;
        return Ok(None);
    };
    let text = normalize(&row.description);
    if kind == FeedKind::Suspensions && is_article_220_window(starts_on, ends_on, &text) {
        report.art_220_dropped += 1;
        return Ok(None);
    }

    let scope = classify_scope(&text);
    let external_id = external_id(kind, scope, municipality.code, &row.date, &text);
    if !seen.insert(external_id.clone()) || already_imported(&external_id).await? {
        report.duplicates += 1;
        return Ok(None);
    }
    let court_unit_id = (scope == CalendarScope::Unit).then_some(comarca.id);
    let court_id = (scope != CalendarScope::National).then_some(tjsp.id);
    if covered_by_active_global(scope, court_id, court_unit_id, starts_on, ends_on).await? {
        report.duplicates += 1;
        return Ok(None);
    }
    Ok(Some(NewRow {
        scope,
        court_id,
        court_unit_id,
        starts_on,
        ends_on,
        text,
        external_id,
    }))
}

async fn insert_suggestion(
    kind: FeedKind,
    row: &Row,
    municipality: &Municipality,
    new_row: NewRow,
) -> laravel::Result<()> {
    let fields = entry_fields(kind, row, &new_row);
    insert_revision(
        laravel::str::uuid().to_string(),
        1,
        None,
        fields,
        CalendarEntryStatus::Suggested,
        Some(format!(
            "Importado do TJSP para {} ({})",
            municipality.name, municipality.code
        )),
        None,
        Some((IMPORT_SOURCE.to_string(), new_row.external_id)),
    )
    .await?;
    Ok(())
}

fn entry_fields(kind: FeedKind, row: &Row, new_row: &NewRow) -> EntryFields {
    let description = truncate(row.description.trim(), 400);
    let source_url = row
        .dje
        .as_deref()
        .filter(|url| url.starts_with("http") && !url.contains("Mensagem.pdf"))
        .unwrap_or(FEED_PAGE);
    EntryFields {
        scope: new_row.scope,
        segment: None,
        court_id: new_row.court_id,
        court_unit_id: new_row.court_unit_id,
        applies_to: classify_records(&new_row.text),
        entry_type: classify_type(kind, &new_row.text),
        starts_on: new_row.starts_on,
        ends_on: new_row.ends_on,
        starts_at: None,
        ends_at: None,
        title: description.clone(),
        legal_basis: format!("Conforme TJSP (Expediente Forense): {description}"),
        source_url: Some(truncate(source_url, 1000)),
        // Imported suggestions start court-only; a lawyer marks a civil holiday when approving or editing it.
        civil_holiday: false,
    }
}

async fn already_imported(external_id: &str) -> laravel::Result<bool> {
    Ok(CalendarEntry::query()
        .filter(CalendarEntry::import_source.eq(IMPORT_SOURCE) & CalendarEntry::import_external_id.eq(external_id))
        .first()
        .await?
        .is_some())
}

/// An active global entry (e.g. a seeded Provimento CSM date) with the same scope and dates already covers the row.
async fn covered_by_active_global(
    scope: CalendarScope,
    court_id: Option<i64>,
    court_unit_id: Option<i64>,
    starts_on: Date,
    ends_on: Date,
) -> laravel::Result<bool> {
    let candidates = CalendarEntry::query()
        .filter(CalendarEntry::firm_id.is_null() & CalendarEntry::is_current.eq(true))
        .filter(CalendarEntry::status.eq(CalendarEntryStatus::Active) & CalendarEntry::scope.eq(scope))
        .filter(CalendarEntry::starts_on.eq(starts_on) & CalendarEntry::ends_on.eq(ends_on))
        .get()
        .await?;
    Ok(candidates
        .iter()
        .any(|e| e.court_id == court_id && e.court_unit_id == court_unit_id))
}

/// `dd/MM/yyyy` or `dd/MM/yyyy a dd/MM/yyyy` (inclusive), as in the feed's `Data` field.
pub fn parse_date_range(text: &str) -> Option<(Date, Date)> {
    let parse = |s: &str| -> Option<Date> {
        let parts: Vec<&str> = s.trim().split('/').collect();
        let [day, month, year] = parts.as_slice() else {
            return None;
        };
        Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).ok()
    };

    let (from, to) = match text.split_once(" a ") {
        Some((from, to)) => (parse(from)?, parse(to)?),
        None => {
            let date = parse(text)?;
            (date, date)
        }
    };
    (from <= to).then_some((from, to))
}

/// Art. 220 CPC and Res. CNJ 244/2016 Art. 3º: counting is suspended 20/12–20/01 by the engine itself, so a
/// deadline-suspension row inside 07–20/01 must not become an entry. Rows that close the court are kept.
pub fn is_article_220_window(starts_on: Date, ends_on: Date, normalized: &str) -> bool {
    let in_window = |d: Date| d.month() == 1 && (7..=20).contains(&d.day());
    in_window(starts_on)
        && in_window(ends_on)
        && starts_on.year() == ends_on.year()
        && !normalized.contains("EXPEDIENTE")
}

fn classify_scope(normalized: &str) -> CalendarScope {
    if normalized.contains("CNJ") && normalized.contains("TERRITORIO NACIONAL") {
        CalendarScope::National
    } else if normalized.contains("PROVIMENTO CSM") {
        CalendarScope::Tribunal
    } else {
        CalendarScope::Unit
    }
}

fn classify_type(kind: FeedKind, normalized: &str) -> CalendarEntryType {
    if normalized.contains("RECESSO") {
        CalendarEntryType::Recess
    } else if kind == FeedKind::Holidays {
        if normalized.contains("SUSPENSAO") {
            CalendarEntryType::NoCourtBusiness
        } else {
            CalendarEntryType::Holiday
        }
    } else if normalized.contains("EXPEDIENTE") {
        CalendarEntryType::NoCourtBusiness
    } else {
        CalendarEntryType::DeadlineSuspension
    }
}

fn classify_records(normalized: &str) -> AppliesTo {
    if normalized.contains("PROCESSOS FISICOS") || normalized.contains("AUTOS FISICOS") {
        AppliesTo::Physical
    } else if normalized.contains("PROCESSOS ELETRONICOS") || normalized.contains("AUTOS ELETRONICOS") {
        AppliesTo::Electronic
    } else {
        AppliesTo::All
    }
}

/// Statewide and national rows repeat for every municipality, so their key leaves the municipality out.
fn external_id(kind: FeedKind, scope: CalendarScope, municipality: i64, date: &str, normalized: &str) -> String {
    let place = match scope {
        CalendarScope::Unit => municipality.to_string(),
        _ => "estado".to_string(),
    };
    format!("{}|{place}|{}|{normalized}", kind.key(), date.trim())
}

/// Uppercase, accents removed, whitespace collapsed: the comparison form for dedup and classification.
pub fn normalize(text: &str) -> String {
    let folded: String = text
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'Á' | 'À' | 'Â' | 'Ã' => 'A',
            'é' | 'ê' | 'É' | 'Ê' => 'E',
            'í' | 'Í' => 'I',
            'ó' | 'ô' | 'õ' | 'Ó' | 'Ô' | 'Õ' => 'O',
            'ú' | 'ü' | 'Ú' | 'Ü' => 'U',
            'ç' | 'Ç' => 'C',
            '–' | '—' => '-',
            other => other,
        })
        .collect();
    folded.to_uppercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}
