use laravel::auth::policy;
use laravel::model::{create, model};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{FirmUser, User};
use crate::support::deadlines::CourtRef;

/// A tribunal identified by its CNJ segment and code (`J.TR`, Res. CNJ 65/2008). Global reference data (ADR 0012).
#[model]
pub struct Court {
    pub id: i64,
    pub segment: i32,
    pub tribunal_code: i32,
    pub acronym: String,
    pub name: String,
    pub state: Option<String>,
    /// IANA time zone of the court's seat (#103, G1), e.g. `America/Sao_Paulo`. NULL = `America/Sao_Paulo`.
    pub time_zone: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Optional hierarchy below a court: comarca, foro regional, subseção, fórum, vara (spike 0008 §7.3).
#[model]
pub struct CourtUnit {
    pub id: i64,
    pub court_id: i64,
    pub parent_id: Option<i64>,
    pub kind: String,
    pub name: String,
    /// The court's own identifier, e.g. TJSP's municipality code (`7066` for São Paulo).
    pub external_code: Option<String>,
    #[default]
    pub active: bool,
    /// IANA time zone where the unit sits, when it differs from the court's (#103, G1; CPC Art. 213 parágrafo
    /// único), e.g. `America/Campo_Grande` for the TRF3's units in Mato Grosso do Sul. NULL = the parent's or court's.
    pub time_zone: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A year whose calendar for the court is complete (statewide act transcribed). Without it, deadlines keep a warning.
#[model]
pub struct CourtCalendarYear {
    pub id: i64,
    pub court_id: i64,
    pub year: i32,
    pub legal_basis: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub const UNIT_KINDS: &[&str] = &[
    "comarca",
    "foro_regional",
    "subsecao",
    "forum",
    "vara",
    "upj",
    "nucleo",
    "turma",
    "other",
];

/// Bound on parent walks so a corrupted hierarchy can never loop.
const MAX_UNIT_DEPTH: usize = 10;

impl Court {
    pub fn code(&self) -> String {
        format!("{}.{:02}", self.segment, self.tribunal_code)
    }

    pub fn label(&self) -> String {
        format!("{} — {}", self.acronym, self.code())
    }

    pub async fn for_ref(court: &CourtRef) -> laravel::Result<Option<Court>> {
        let (Some(segment), Some(tribunal)) = (court.segment, court.tribunal) else {
            return Ok(None);
        };

        Court::query()
            .filter(Court::segment.eq(i32::from(segment)) & Court::tribunal_code.eq(i32::from(tribunal)))
            .first()
            .await
    }

    pub async fn all_ordered() -> laravel::Result<Vec<Court>> {
        Court::query()
            .order_by(Court::segment.asc())
            .order_by(Court::tribunal_code.asc())
            .get()
            .await
    }
}

impl CourtUnit {
    /// A comarca of `court` keyed by the court's own code (TJSP municipality code), created on first use.
    pub async fn find_or_create_comarca(court: &Court, name: &str, external_code: &str) -> laravel::Result<CourtUnit> {
        if let Some(existing) = CourtUnit::query()
            .filter(CourtUnit::court_id.eq(court.id) & CourtUnit::external_code.eq(external_code))
            .first()
            .await?
        {
            return Ok(existing);
        }

        create!(CourtUnit {
            court_id: court.id,
            kind: "comarca".to_string(),
            name: name.to_string(),
            external_code: Some(external_code.to_string()),
        })
        .await
    }

    /// The unit named in `court.unit` and all its ancestors, if it belongs to `court_row`.
    pub async fn chain_for(court_row: &Court, court: &CourtRef) -> laravel::Result<Vec<i64>> {
        let Some(mut next) = court.unit.as_deref().and_then(|u| u.parse::<i64>().ok()) else {
            return Ok(Vec::new());
        };

        let mut chain = Vec::new();
        for _ in 0..MAX_UNIT_DEPTH {
            let Some(unit) = CourtUnit::query()
                .filter(CourtUnit::id.eq(next) & CourtUnit::court_id.eq(court_row.id))
                .first()
                .await?
            else {
                break;
            };
            chain.push(unit.id);
            match unit.parent_id {
                Some(parent) if !chain.contains(&parent) => next = parent,
                _ => break,
            }
        }

        Ok(chain)
    }
}

/// A court or unit offered in the deadline form and the calendar pages (`8.26` or `8.26/12`).
#[derive(Clone, Debug, Serialize)]
pub struct CourtOption {
    pub court_id: i64,
    pub court_unit_id: Option<i64>,
    pub code: String,
    pub label: String,
    pub segment: i32,
}

/// Seeded courts and their active units, ordered for selects.
pub async fn court_options() -> laravel::Result<Vec<CourtOption>> {
    let courts = Court::all_ordered().await?;
    let units = CourtUnit::query()
        .filter(CourtUnit::active.eq(true))
        .order_by(CourtUnit::name.asc())
        .order_by(CourtUnit::id.asc())
        .get()
        .await?;

    let mut options = Vec::new();
    for court in &courts {
        options.push(CourtOption {
            court_id: court.id,
            court_unit_id: None,
            code: court.code(),
            label: court.label(),
            segment: court.segment,
        });
        for unit in units.iter().filter(|u| u.court_id == court.id) {
            let code = format!("{}/{}", court.code(), unit.id);
            options.push(CourtOption {
                court_id: court.id,
                court_unit_id: Some(unit.id),
                label: format!("{} — {} — {}", court.acronym, unit.name, code),
                code,
                segment: court.segment,
            });
        }
    }

    Ok(options)
}

/// The court and units a form about one case offers (#430): only units of the case's court.
#[derive(Debug, Default, Serialize)]
pub struct UnitChoices {
    /// The bare court code (`8.26`), `None` when the court is unknown.
    pub court: Option<String>,
    pub units: Vec<CourtOption>,
}

pub async fn unit_choices(court: &CourtRef) -> laravel::Result<UnitChoices> {
    let Some(code) = bare_court(court).code() else {
        return Ok(UnitChoices::default());
    };
    let prefix = format!("{code}/");
    let mut units = court_options().await?;
    units.retain(|option| option.code.starts_with(&prefix));
    Ok(UnitChoices {
        court: Some(code),
        units,
    })
}

/// The one active unit of `court` whose name is the court organ's name, ignoring only case and spacing. A partial
/// name never matches, and several matches mean `None`: a wrong unit would move a fatal date later (#430).
pub async fn unit_named(court: &CourtRef, organ: &str) -> laravel::Result<Option<String>> {
    let Some(court_row) = Court::for_ref(court).await? else {
        return Ok(None);
    };
    let wanted = comparable_name(organ);
    let units = CourtUnit::query()
        .filter(CourtUnit::court_id.eq(court_row.id) & CourtUnit::active.eq(true))
        .get()
        .await?;
    let mut matches = units.iter().filter(|unit| comparable_name(&unit.name) == wanted);
    Ok(match (matches.next(), matches.next()) {
        (Some(unit), None) => Some(format!("{}/{}", court_row.code(), unit.id)),
        _ => None,
    })
}

fn comparable_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// What a form chose within the court of `base`: the bare court (`8.26`) or one of its active units (`8.26/12`).
/// `None` for anything else, including a unit of another court.
pub async fn choose_unit(base: &CourtRef, code: &str) -> laravel::Result<Option<CourtRef>> {
    let base = bare_court(base);
    let Some(chosen) = CourtRef::parse(code) else {
        return Ok(None);
    };
    if base.segment.is_none() || bare_court(&chosen) != base {
        return Ok(None);
    }
    let Some(unit) = chosen.unit else {
        return Ok(Some(base));
    };
    let (Ok(unit_id), Some(court_row)) = (unit.parse::<i64>(), Court::for_ref(&base).await?) else {
        return Ok(None);
    };
    let found = CourtUnit::query()
        .filter(CourtUnit::id.eq(unit_id) & CourtUnit::court_id.eq(court_row.id) & CourtUnit::active.eq(true))
        .first()
        .await?;
    Ok(found.map(|unit| CourtRef {
        unit: Some(unit.id.to_string()),
        ..base
    }))
}

fn bare_court(court: &CourtRef) -> CourtRef {
    CourtRef {
        unit: None,
        ..court.clone()
    }
}

/// Courts are global, read-only reference data: any active member of a firm may list them.
pub struct CourtPolicy;

#[policy]
impl CourtPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::active_in_firm(user.id, firm_id)
            .await
            .is_ok_and(|membership| membership.is_some())
    }
}

/// Default zone when neither the unit nor the court records one: the firm's (AGENTS.md: `America/Sao_Paulo`).
pub const DEFAULT_TIME_ZONE: &str = "America/Sao_Paulo";

/// The court's local time zone for CPC Art. 213 parágrafo único ("O horário vigente no juízo perante o qual o ato deve
/// ser praticado será considerado para fins de atendimento do prazo."; #103, G1): the unit's zone, else its
/// ancestors', else the court's, else `America/Sao_Paulo`. A value that is not a valid IANA zone is skipped, so a bad
/// row can never break a filing.
pub async fn time_zone_for(court: &CourtRef) -> laravel::Result<String> {
    let Some(court_row) = Court::for_ref(court).await? else {
        return Ok(DEFAULT_TIME_ZONE.to_string());
    };

    let mut candidates = Vec::new();
    for unit_id in CourtUnit::chain_for(&court_row, court).await? {
        if let Some(unit) = CourtUnit::query().filter(CourtUnit::id.eq(unit_id)).first().await? {
            candidates.push(unit.time_zone);
        }
    }
    candidates.push(court_row.time_zone);

    Ok(candidates
        .into_iter()
        .flatten()
        .find(|zone| is_valid_time_zone(zone))
        .unwrap_or_else(|| DEFAULT_TIME_ZONE.to_string()))
}

pub fn is_valid_time_zone(zone: &str) -> bool {
    laravel::time::tz::TimeZone::get(zone).is_ok()
}
