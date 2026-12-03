//! Court calendar reference data (#25, #97): TJSP, TRF3 and TRT2 (owner decision, spike 0008), plus the STF and
//! STJ férias and recess (#104).
//!
//! Idempotent: courts are matched by `J.TR`, units by external code, entries by `(import_source = "seed", key)`.
//! Existing rows are never updated in place. A seed that carries a `revision_reason` and differs from the stored
//! current revision gets a new revision (append-only, ADR 0012), e.g. a suggestion confirmed by the official act.
//! Dates the engine already applies by statute (national holidays, Lei 5.010/1966 Art. 62 for J = 4, and the Art.
//! 220 CPC window) are not seeded. Sources: docs/domain/court-calendar.md §8 (checked 2026-12-03).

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

const TJSP_FEED: &str = "https://www.tjsp.jus.br/CanaisComunicacao/Feriados/ExpedienteForense";
const TRT2_CALENDAR: &str = "https://ww2.trt2.jus.br/servicos/agenda/feriados-e-suspensoes-de-expediente";
const TRF3_CALENDAR: &str = "https://www.trf3.jus.br/seju/calendario-dos-feriados";
const PROV_2026: &str = "Provimento CSM nº 2.813/2025 (DJE 25/11/2025)";
const PROV_2027: &str = "Provimento CSM nº 2.850/2026 (DEJESP 17/11/2026)";

// TRT2 annual calendars (Portarias GP) and post-recess deadline suspensions (Portarias GP/CR), from TRT2's own
// normative repository (Basis), read on 2026-12-03. Their annexes match the calendar page above.
const TRT2_GP_2026: &str = "Portaria GP nº 50, de 02/10/2025 (DEJT-2 Adm. nº 4322, 03/10/2025)";
const TRT2_GP_2026_URL: &str = "https://basis.trt2.jus.br/handle/123456789/17686";
const TRT2_GP_2027: &str = "Portaria GP nº 19, de 12/08/2026 (DEJT-2 Adm. nº 4537, 14/08/2026)";
const TRT2_GP_2027_URL: &str = "https://basis.trt2.jus.br/handle/123456789/18580";
const TRT2_GPCR_2026: &str = "Portaria GP/CR nº 15, de 28/10/2025 (DEJT-2 Adm. nº 4340, 29/10/2025), Art. 1º";
const TRT2_GPCR_2026_URL: &str = "https://basis.trt2.jus.br/handle/123456789/17736";
const TRT2_GPCR_2027: &str = "Portaria GP/CR nº 30, de 19/11/2026 (DEJT-2 Adm. nº 4591, 23/11/2026), Art. 1º";
const TRT2_GPCR_2027_URL: &str = "https://basis.trt2.jus.br/handle/123456789/18973";
const SP_MUNICIPAL: &str = "Lei Municipal de São Paulo nº 14.485/2007, Art. 10";

// TRF3: the Tribunal (Portarias CATRF3R) and the first instance (Portarias CJF3R) publish separate acts with the
// same court-wide days in 2026 and 2027; the J.TR 4.03 covers both. Read on 2026-12-03.
const TRF3_2026: &str =
    "Portaria CATRF3R nº 48/2025 (Tribunal; DE Adm. nº 170, 12/09/2025) e Portaria CJF3R nº 764/2025 (1º grau)";
const TRF3_2026_URL: &str = "https://www.trf3.jus.br/documentos/seju/Feriados/2025/Portaria_CATRF3R_12304053.pdf";
const TRF3_CATRF3R_58_URL: &str =
    "https://www.trf3.jus.br/documentos/seju/Feriados/2025/SEI_13298862_Portaria_CATRF3R_58.pdf";
const TRF3_CATRF3R_53_URL: &str = "https://www.trf3.jus.br/documentos/seju/Feriados/2025/Portaria_CATRF3R_12840440.pdf";
const CJF3R_764_URL: &str = "https://web.trf3.jus.br/atos-normativos/atos-normativos-dir/Conselho%20da%20Justi%C3%A7a/Portarias/2025/Portaria0764.htm";
const TRF3_2027: &str =
    "Portaria CATRF3R nº 59/2026 (Tribunal; DE Adm. nº 161, 01/09/2026) e Portaria CJF3R nº 867/2026 (1º grau)";
const TRF3_2027_URL: &str = "https://www.trf3.jus.br/documentos/seju/Feriados/2027/Portaria_CATRF3R_13451408.pdf";
const CJF3R_867_URL: &str = "https://web.trf3.jus.br/atos-normativos/atos-normativos-dir/Conselho%20da%20Justi%C3%A7a/Portarias/2026/Portaria0867.htm";

/// Reason recorded when a seed revises a row seeded by #25 (suggestions confirmed, sources now read).
const CONFIRMED_97: &str = "Confirmado no ato oficial do tribunal, lido em 03/12/2026 (#97)";

pub async fn seed() -> laravel::Result<()> {
    let tjsp = court(8, 26, "TJSP", "Tribunal de Justiça do Estado de São Paulo", Some("SP")).await?;
    let trf3 = court(4, 3, "TRF3", "Tribunal Regional Federal da 3ª Região", None).await?;
    let trt2 = court(5, 2, "TRT2", "Tribunal Regional do Trabalho da 2ª Região", Some("SP")).await?;
    let stf = court(1, 0, "STF", "Supremo Tribunal Federal", Some("DF")).await?;
    let stj = court(3, 0, "STJ", "Superior Tribunal de Justiça", Some("DF")).await?;
    let sao_paulo = CourtUnit::find_or_create_comarca(&tjsp, "Comarca de São Paulo", "7066").await?;
    let units = Trf3Units {
        sede: unit(&trf3, None, "other", "Sede do Tribunal em São Paulo", "trf3-sede-sp").await?,
        ms: unit(
            &trf3,
            None,
            "turma",
            "Turma Regional de Mato Grosso do Sul",
            "trf3-turma-ms",
        )
        .await?,
        sjsp: unit(&trf3, None, "other", "Seção Judiciária do Estado de São Paulo", "jfsp").await?,
    };
    let sp_subsecao = unit(
        &trf3,
        Some(units.sjsp.id),
        "subsecao",
        "1ª Subseção Judiciária — São Paulo",
        "jfsp-01",
    )
    .await?;
    let trt2_sao_paulo = unit(&trt2, None, "other", "Município de São Paulo (sede)", "trt2-sao-paulo").await?;

    calendar_year(
        &tjsp,
        2026,
        &format!("{PROV_2026}, alterado pelo Provimento CSM nº 2.845/2026"),
    )
    .await?;
    calendar_year(&tjsp, 2027, PROV_2027).await?;
    calendar_year(&trf3, 2026, &format!("{TRF3_2026}; Portaria CATRF3R nº 58/2026")).await?;
    calendar_year(&trf3, 2027, TRF3_2027).await?;
    calendar_year(&trt2, 2026, TRT2_GP_2026).await?;
    calendar_year(&trt2, 2027, TRT2_GP_2027).await?;

    for seed in tjsp_entries(&tjsp, &sao_paulo) {
        entry(seed).await?;
    }
    for seed in trt2_entries(&trt2, &trt2_sao_paulo) {
        entry(seed).await?;
    }
    for seed in trf3_entries(&trf3, &units, &sp_subsecao) {
        entry(seed).await?;
    }
    entry(national_suggestions()).await?;

    // #104: Brasília (DF) follows America/Sao_Paulo; the STJ's 2026 calendar also prints the 2027 days.
    calendar_year(&stj, 2026, STJ_CALENDAR_2026).await?;
    calendar_year(&stj, 2027, STJ_CALENDAR_2026).await?;
    for seed in stf_entries(&stf).into_iter().chain(stj_entries(&stj)) {
        entry(seed).await?;
    }

    Ok(())
}

const CIVIL_HOLIDAY_REVISION: &str = "Marcado como feriado civil (estadual ou municipal), que prorroga prazos materiais extrajudiciais (Código Civil, Art. 132, §1º)";

struct Seed {
    key: &'static str,
    status: CalendarEntryStatus,
    fields: EntryFields,
    /// When set, a stored current revision that differs from this seed gets a new revision with this reason.
    revision_reason: Option<&'static str>,
}

struct Trf3Units {
    sede: CourtUnit,
    ms: CourtUnit,
    sjsp: CourtUnit,
}

async fn court(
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

async fn unit(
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

async fn calendar_year(court: &Court, year: i32, legal_basis: &str) -> laravel::Result<()> {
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

async fn entry(seed: Seed) -> laravel::Result<()> {
    let current = CalendarEntry::query()
        .filter(CalendarEntry::firm_id.is_null() & CalendarEntry::import_source.eq(SEED_SOURCE))
        .filter(CalendarEntry::import_external_id.eq(seed.key) & CalendarEntry::is_current.eq(true))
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
        Some((SEED_SOURCE.to_string(), seed.key.to_string())),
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
    let import = (SEED_SOURCE.to_string(), seed.key.to_string());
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

fn d(s: &str) -> Date {
    s.parse().expect("valid seed date")
}

fn ts(s: &str) -> Timestamp {
    s.parse().expect("valid seed timestamp")
}

#[allow(clippy::too_many_arguments)]
fn tribunal(
    court: &Court,
    key: &'static str,
    status: CalendarEntryStatus,
    entry_type: CalendarEntryType,
    from: &str,
    to: &str,
    title: &str,
    legal_basis: &str,
    source_url: &str,
) -> Seed {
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
            civil_holiday: is_civil_holiday_key(key),
        },
        revision_reason: None,
    }
}

/// A seed limited to one unit (and its descendants) of the court.
#[allow(clippy::too_many_arguments)]
fn unit_entry(
    court: &Court,
    unit: &CourtUnit,
    key: &'static str,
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

/// TJSP statewide days (Provimentos CSM) for 2026 and 2027, from TJSP's own feed (spike 0008 §8). National holidays
/// (21/04, 01/05, 07/09, 12/10, 02/11, 15/11, 20/11) are applied by code and not repeated here.
fn tjsp_entries(tjsp: &Court, sao_paulo: &CourtUnit) -> Vec<Seed> {
    use CalendarEntryStatus::Active;
    use CalendarEntryType::{Holiday, NoCourtBusiness, PartialHours, Recess};

    let t = |key, kind, from, to, title: &str, basis: &str| {
        tribunal(tjsp, key, Active, kind, from, to, title, basis, TJSP_FEED)
    };
    let suspension = "suspensão do expediente forense";
    let p26 = PROV_2026;
    let p27 = PROV_2027;
    let recess26 = format!("RITJSP, Art. 116, §2º; {PROV_2026}");
    let recess27 = format!("RITJSP, Art. 116, §2º; {PROV_2027}");
    let data_magna = |p: &str| format!("{p}; Lei Estadual SP 9.497/1997 (TODO(legal) L11)");

    let mut seeds = vec![
        t(
            "tjsp-2026-recesso-janeiro",
            Recess,
            "2026-01-01",
            "2026-01-06",
            "Recesso forense",
            &recess26,
        ),
        t(
            "tjsp-2026-carnaval-segunda",
            NoCourtBusiness,
            "2026-02-16",
            "2026-02-16",
            "Carnaval (segunda-feira)",
            p26,
        ),
        t(
            "tjsp-2026-carnaval-terca",
            NoCourtBusiness,
            "2026-02-17",
            "2026-02-17",
            "Carnaval (terça-feira)",
            p26,
        ),
        t(
            "tjsp-2026-quinta-santa",
            NoCourtBusiness,
            "2026-04-02",
            "2026-04-02",
            "Quinta-feira Santa",
            p26,
        ),
        t(
            "tjsp-2026-sexta-paixao",
            Holiday,
            "2026-04-03",
            "2026-04-03",
            "Sexta-feira da Paixão",
            p26,
        ),
        t(
            "tjsp-2026-04-20",
            NoCourtBusiness,
            "2026-04-20",
            "2026-04-20",
            suspension,
            p26,
        ),
        t(
            "tjsp-2026-corpus-christi",
            NoCourtBusiness,
            "2026-06-04",
            "2026-06-04",
            "Corpus Christi",
            p26,
        ),
        t(
            "tjsp-2026-06-05",
            NoCourtBusiness,
            "2026-06-05",
            "2026-06-05",
            suspension,
            p26,
        ),
        t(
            "tjsp-2026-data-magna",
            Holiday,
            "2026-07-09",
            "2026-07-09",
            "Data Magna do Estado de São Paulo",
            &data_magna(p26),
        ),
        t(
            "tjsp-2026-07-10",
            NoCourtBusiness,
            "2026-07-10",
            "2026-07-10",
            suspension,
            p26,
        ),
        t(
            "tjsp-2026-dia-do-servidor",
            NoCourtBusiness,
            "2026-10-30",
            "2026-10-30",
            "Dia do Servidor Público (transferido de 28/10)",
            "Provimento CSM nº 2.813/2025, alterado pelo Provimento CSM nº 2.845/2026",
        ),
        t(
            "tjsp-2026-12-07",
            NoCourtBusiness,
            "2026-12-07",
            "2026-12-07",
            suspension,
            p26,
        ),
        t(
            "tjsp-2026-dia-da-justica",
            NoCourtBusiness,
            "2026-12-08",
            "2026-12-08",
            "Dia da Justiça",
            p26,
        ),
        t(
            "tjsp-2026-recesso-dezembro",
            Recess,
            "2026-12-20",
            "2026-12-31",
            "Recesso forense",
            &recess26,
        ),
        t(
            "tjsp-2027-recesso-janeiro",
            Recess,
            "2027-01-01",
            "2027-01-06",
            "Recesso forense",
            &recess27,
        ),
        t(
            "tjsp-2027-carnaval-segunda",
            NoCourtBusiness,
            "2027-02-08",
            "2027-02-08",
            "Carnaval (segunda-feira)",
            p27,
        ),
        t(
            "tjsp-2027-carnaval-terca",
            NoCourtBusiness,
            "2027-02-09",
            "2027-02-09",
            "Carnaval (terça-feira)",
            p27,
        ),
        t(
            "tjsp-2027-quinta-santa",
            NoCourtBusiness,
            "2027-03-25",
            "2027-03-25",
            "Quinta-feira Santa",
            p27,
        ),
        t(
            "tjsp-2027-sexta-paixao",
            Holiday,
            "2027-03-26",
            "2027-03-26",
            "Sexta-feira da Paixão",
            p27,
        ),
        t(
            "tjsp-2027-corpus-christi",
            NoCourtBusiness,
            "2027-05-27",
            "2027-05-27",
            "Corpus Christi",
            p27,
        ),
        t(
            "tjsp-2027-05-28",
            NoCourtBusiness,
            "2027-05-28",
            "2027-05-28",
            suspension,
            p27,
        ),
        t(
            "tjsp-2027-data-magna",
            Holiday,
            "2027-07-09",
            "2027-07-09",
            "Data Magna do Estado de São Paulo",
            &data_magna(p27),
        ),
        t(
            "tjsp-2027-09-06",
            NoCourtBusiness,
            "2027-09-06",
            "2027-09-06",
            suspension,
            p27,
        ),
        t(
            "tjsp-2027-10-11",
            NoCourtBusiness,
            "2027-10-11",
            "2027-10-11",
            suspension,
            p27,
        ),
        t(
            "tjsp-2027-dia-do-servidor",
            NoCourtBusiness,
            "2027-10-28",
            "2027-10-28",
            "Dia do Servidor Público",
            p27,
        ),
        t(
            "tjsp-2027-11-01",
            NoCourtBusiness,
            "2027-11-01",
            "2027-11-01",
            suspension,
            p27,
        ),
        t(
            "tjsp-2027-dia-da-justica",
            NoCourtBusiness,
            "2027-12-08",
            "2027-12-08",
            "Dia da Justiça",
            p27,
        ),
        t(
            "tjsp-2027-recesso-dezembro",
            Recess,
            "2027-12-20",
            "2027-12-31",
            "Recesso forense",
            &recess27,
        ),
    ];

    // Ash Wednesday: public service only from 13h (Provimentos CSM 2.813/2025 and 2.850/2026, Art. 2º).
    for (key, date, start, basis) in [
        ("tjsp-2026-quarta-cinzas", "2026-02-18", "2026-02-18T16:00:00Z", p26),
        ("tjsp-2027-quarta-cinzas", "2027-02-10", "2027-02-10T16:00:00Z", p27),
    ] {
        let mut seed = t(
            key,
            PartialHours,
            date,
            date,
            "Quarta-feira de Cinzas — expediente a partir das 13h",
            basis,
        );
        seed.fields.legal_basis = format!("{basis}, Art. 2º; CPC Art. 224 §1º");
        seed.fields.starts_at = Some(ts(start));
        seeds.push(seed);
    }

    // São Paulo city anniversary (municipal holiday), as returned by TJSP for municipality 7066 in 2026 (a Sunday).
    seeds.push(Seed {
        key: "tjsp-2026-sp-aniversario",
        status: Active,
        fields: EntryFields {
            scope: CalendarScope::Unit,
            segment: None,
            court_id: Some(tjsp.id),
            court_unit_id: Some(sao_paulo.id),
            applies_to: AppliesTo::All,
            entry_type: Holiday,
            starts_on: d("2026-01-25"),
            ends_on: d("2026-01-25"),
            starts_at: None,
            ends_at: None,
            title: "Fundação da Cidade de São Paulo".to_string(),
            legal_basis: "Feriado municipal de São Paulo, conforme calendário do TJSP (município 7066)".to_string(),
            source_url: Some(TJSP_FEED.to_string()),
            civil_holiday: true,
        },
        revision_reason: None,
    });
    // 25/01/2027 is a Monday. Lei Municipal 14.485/2007, Art. 10; returned by TJSP's feed for municipality 7066 and
    // year 2027 ("FUNDAÇÃO DA CIDADE DE SÃO PAULO"), read on 2026-12-03.
    seeds.push(unit_entry(
        tjsp,
        sao_paulo,
        "tjsp-2027-sp-aniversario",
        Active,
        Holiday,
        "2027-01-25",
        "Fundação da Cidade de São Paulo",
        &format!("Feriado municipal de São Paulo ({SP_MUNICIPAL}), conforme calendário do TJSP (município 7066)"),
        TJSP_FEED,
    ));
    // Sexta-feira Santa and Corpus Christi are also civil holidays of the City of São Paulo (Lei municipal
    // 14.485/2007, Art. 10). The statewide TJSP closures above stay court-only, because these holidays vary by city;
    // these unit entries mark them civil for the capital, so extrajudicial deadlines there are extended (Código
    // Civil Art. 132 §1º).
    for (key, on, title) in [
        (
            "tjsp-2026-sp-sexta-paixao",
            "2026-04-03",
            "Sexta-feira Santa (São Paulo)",
        ),
        (
            "tjsp-2026-sp-corpus-christi",
            "2026-06-04",
            "Corpus Christi (São Paulo)",
        ),
        (
            "tjsp-2027-sp-sexta-paixao",
            "2027-03-26",
            "Sexta-feira Santa (São Paulo)",
        ),
        (
            "tjsp-2027-sp-corpus-christi",
            "2027-05-27",
            "Corpus Christi (São Paulo)",
        ),
    ] {
        seeds.push(unit_entry(
            tjsp,
            sao_paulo,
            key,
            Active,
            Holiday,
            on,
            title,
            &format!("Feriado municipal de São Paulo ({SP_MUNICIPAL})"),
            TJSP_FEED,
        ));
    }

    seeds
}

/// TRT2 (J = 5): Lei 5.010/1966 Art. 62 is not applied by code to the labour justice (TODO(legal) L2), so every day of
/// the annual Portaria GP is seeded except the national holidays. Municipal holidays are seeded for the city of São
/// Paulo only (the TJSP precedent); fórum-level suspensions (Portarias GP/CR) are not seeded.
fn trt2_entries(trt2: &Court, sao_paulo: &CourtUnit) -> Vec<Seed> {
    use CalendarEntryStatus::Active;
    use CalendarEntryType::{DeadlineSuspension, Holiday, NoCourtBusiness, Recess};

    let gp26 = TRT2_GP_2026;
    let gp27 = TRT2_GP_2027;
    let lei_5010 = |gp: &str| format!("{gp}; Lei 5.010/1966, Art. 62 (TODO(legal) L2)");
    let t26 = |key, kind, from, to, title: &str, basis: &str| {
        tribunal(trt2, key, Active, kind, from, to, title, basis, TRT2_GP_2026_URL)
    };
    let t27 = |key, kind, from, to, title: &str, basis: &str| {
        tribunal(trt2, key, Active, kind, from, to, title, basis, TRT2_GP_2027_URL)
    };
    let suspension = "Suspensão do expediente em toda a 2ª Região";
    let data_magna = |gp: &str| format!("{gp}; Lei Estadual SP 9.497/1997 (TODO(legal) L11)");

    let mut seeds = vec![
        t26(
            "trt2-2026-recesso-janeiro",
            Recess,
            "2026-01-01",
            "2026-01-06",
            "Recesso forense",
            &format!("{gp26}; Lei 5.010/1966, Art. 62, I"),
        ),
        tribunal(
            trt2,
            "trt2-2026-prazos-janeiro",
            Active,
            DeadlineSuspension,
            "2026-01-21",
            "2026-01-23",
            "Suspensão dos prazos processuais (complementar ao Art. 775-A CLT)",
            TRT2_GPCR_2026,
            TRT2_GPCR_2026_URL,
        ),
        t26(
            "trt2-2026-carnaval",
            Holiday,
            "2026-02-16",
            "2026-02-17",
            "Carnaval",
            &lei_5010(gp26),
        ),
        t26(
            "trt2-2026-quarta-cinzas",
            NoCourtBusiness,
            "2026-02-18",
            "2026-02-18",
            "Quarta-feira de Cinzas — suspensão do expediente",
            gp26,
        ),
        t26(
            "trt2-2026-semana-santa",
            Holiday,
            "2026-04-01",
            "2026-04-05",
            "Semana Santa",
            &lei_5010(gp26),
        ),
        t26(
            "trt2-2026-04-20",
            NoCourtBusiness,
            "2026-04-20",
            "2026-04-20",
            suspension,
            gp26,
        ),
        t26(
            "trt2-2026-06-05",
            NoCourtBusiness,
            "2026-06-05",
            "2026-06-05",
            suspension,
            gp26,
        ),
        t26(
            "trt2-2026-data-magna",
            Holiday,
            "2026-07-09",
            "2026-07-09",
            "Data Magna do Estado de São Paulo",
            &data_magna(gp26),
        ),
        t26(
            "trt2-2026-07-10",
            NoCourtBusiness,
            "2026-07-10",
            "2026-07-10",
            suspension,
            gp26,
        ),
        t26(
            "trt2-2026-cursos-juridicos",
            Holiday,
            "2026-08-10",
            "2026-08-10",
            "Dia da Instalação dos Cursos Jurídicos (antecipado de 11/08)",
            &lei_5010(gp26),
        ),
        t26(
            "trt2-2026-dia-do-servidor",
            NoCourtBusiness,
            "2026-10-30",
            "2026-10-30",
            "Dia do Servidor Público (transferido de 28/10)",
            &format!("{gp26}; Lei 8.112/1990"),
        ),
        t26(
            "trt2-2026-dia-da-justica",
            Holiday,
            "2026-12-07",
            "2026-12-07",
            "Dia da Justiça (antecipado de 08/12)",
            &lei_5010(gp26),
        ),
        t27(
            "trt2-2027-carnaval",
            Holiday,
            "2027-02-08",
            "2027-02-09",
            "Carnaval",
            &lei_5010(gp27),
        ),
        tribunal(
            trt2,
            "trt2-2027-prazos-janeiro",
            Active,
            DeadlineSuspension,
            "2027-01-21",
            "2027-01-22",
            "Suspensão dos prazos processuais (complementar ao Art. 775-A CLT)",
            TRT2_GPCR_2027,
            TRT2_GPCR_2027_URL,
        ),
        t27(
            "trt2-2027-quarta-cinzas",
            NoCourtBusiness,
            "2027-02-10",
            "2027-02-10",
            "Quarta-feira de Cinzas — suspensão do expediente",
            gp27,
        ),
        t27(
            "trt2-2027-semana-santa",
            Holiday,
            "2027-03-24",
            "2027-03-28",
            "Semana Santa",
            &lei_5010(gp27),
        ),
        t27(
            "trt2-2027-05-28",
            NoCourtBusiness,
            "2027-05-28",
            "2027-05-28",
            suspension,
            gp27,
        ),
        t27(
            "trt2-2027-data-magna",
            Holiday,
            "2027-07-09",
            "2027-07-09",
            "Data Magna do Estado de São Paulo",
            &data_magna(gp27),
        ),
        t27(
            "trt2-2027-cursos-juridicos",
            Holiday,
            "2027-08-11",
            "2027-08-11",
            "Dia da Instalação dos Cursos Jurídicos",
            &lei_5010(gp27),
        ),
        t27(
            "trt2-2027-09-06",
            NoCourtBusiness,
            "2027-09-06",
            "2027-09-06",
            suspension,
            gp27,
        ),
        t27(
            "trt2-2027-10-11",
            NoCourtBusiness,
            "2027-10-11",
            "2027-10-11",
            suspension,
            gp27,
        ),
        t27(
            "trt2-2027-dia-do-servidor",
            NoCourtBusiness,
            "2027-10-29",
            "2027-10-29",
            "Dia do Servidor Público (transferido de 28/10)",
            &format!("{gp27}; Lei 8.112/1990"),
        ),
        t27(
            "trt2-2027-todos-os-santos",
            Holiday,
            "2027-11-01",
            "2027-11-01",
            "Dia de Todos os Santos",
            &lei_5010(gp27),
        ),
        t27(
            "trt2-2027-dia-da-justica",
            Holiday,
            "2027-12-08",
            "2027-12-08",
            "Dia da Justiça",
            &lei_5010(gp27),
        ),
        t27(
            "trt2-2027-recesso-dezembro",
            Recess,
            "2027-12-20",
            "2027-12-31",
            "Recesso forense",
            &format!("{gp27}; Lei 5.010/1966, Art. 62, I"),
        ),
    ];

    // Seeded by #25 from the calendar page with the basis "não confirmada"; now confirmed by the Portarias GP.
    for (key, kind, from, to, title, basis) in [
        (
            "trt2-2026-todos-os-santos",
            Holiday,
            "2026-11-01",
            "2026-11-01",
            "Dia de Todos os Santos",
            lei_5010(gp26),
        ),
        (
            "trt2-2026-recesso",
            Recess,
            "2026-12-20",
            "2027-01-06",
            "Recesso forense",
            format!("{gp26} (20–31/12/2026) e {gp27} (01–06/01/2027); Lei 5.010/1966, Art. 62, I"),
        ),
    ] {
        let mut seed = tribunal(trt2, key, Active, kind, from, to, title, &basis, TRT2_CALENDAR);
        seed.revision_reason = Some(CONFIRMED_97);
        seeds.push(seed);
    }

    // City of São Paulo (TRT2 "São Paulo (sede)"): 25/01 and Corpus Christi are municipal holidays (Lei Municipal
    // 14.485/2007, Art. 10), listed per municipality in the annexes; Good Friday is covered by the Semana Santa rows.
    for (key, date, title, gp, url) in [
        (
            "trt2-2026-sp-aniversario",
            "2026-01-25",
            "Aniversário do Município de São Paulo",
            gp26,
            TRT2_GP_2026_URL,
        ),
        (
            "trt2-2026-sp-corpus-christi",
            "2026-06-04",
            "Corpus Christi (São Paulo)",
            gp26,
            TRT2_GP_2026_URL,
        ),
        (
            "trt2-2027-sp-aniversario",
            "2027-01-25",
            "Aniversário do Município de São Paulo",
            gp27,
            TRT2_GP_2027_URL,
        ),
        (
            "trt2-2027-sp-corpus-christi",
            "2027-05-27",
            "Corpus Christi (São Paulo)",
            gp27,
            TRT2_GP_2027_URL,
        ),
    ] {
        seeds.push(unit_entry(
            trt2,
            sao_paulo,
            key,
            Active,
            Holiday,
            date,
            title,
            &format!("{gp}; {SP_MUNICIPAL}"),
            url,
        ));
    }

    seeds
}

/// TRF3 (J = 4). Carnaval, Holy Week Wed–Sun, 11/08, 01/11, 08/12 and 20/12–06/01 (which holds 24/12 and 31/12) are
/// Lei 5.010/1966 Art. 62 days already applied by code. Court-wide days are in both the Tribunal's and the first
/// instance's acts; days limited to the Tribunal's seat, the MS regional panel or the SP judicial section go on units.
fn trf3_entries(trf3: &Court, units: &Trf3Units, sp_subsecao: &CourtUnit) -> Vec<Seed> {
    use CalendarEntryStatus::{Active, Suggested};
    use CalendarEntryType::{DeadlineSuspension, Holiday, NoCourtBusiness, PartialHours};

    let p26 = TRF3_2026;
    let p27 = TRF3_2027;
    let t26 = |key, kind, on, title: &str, basis: &str| {
        tribunal(trf3, key, Active, kind, on, on, title, basis, TRF3_2026_URL)
    };
    let t27 = |key, kind, on, title: &str, basis: &str| {
        tribunal(trf3, key, Active, kind, on, on, title, basis, TRF3_2027_URL)
    };
    let art = |p: &str, a: &str| format!("{p}, {a}");

    let mut seeds = vec![
        t26(
            "trf3-2026-corpus-christi",
            NoCourtBusiness,
            "2026-06-04",
            "Corpus Christi",
            &art(p26, "Art. 1º"),
        ),
        t26(
            "trf3-2026-dia-do-servidor",
            NoCourtBusiness,
            "2026-10-30",
            "Dia do Servidor Público (transferido de 28/10)",
            &art(p26, "Art. 1º"),
        ),
        t27(
            "trf3-2027-corpus-christi",
            NoCourtBusiness,
            "2027-05-27",
            "Corpus Christi",
            &art(p27, "Art. 1º"),
        ),
        t27(
            "trf3-2027-05-28",
            NoCourtBusiness,
            "2027-05-28",
            "Sem expediente",
            &art(p27, "Art. 2º"),
        ),
        t27(
            "trf3-2027-09-06",
            NoCourtBusiness,
            "2027-09-06",
            "Sem expediente",
            &art(p27, "Art. 2º"),
        ),
        // Art. 2º closes the whole court; in MS the day is also the state's creation holiday (Art. 1º, Art. 2º §2º).
        t27(
            "trf3-2027-10-11",
            NoCourtBusiness,
            "2027-10-11",
            "Sem expediente (em MS, Criação do Estado de Mato Grosso do Sul)",
            &art(p27, "Arts. 1º e 2º"),
        ),
        t27(
            "trf3-2027-dia-do-servidor",
            NoCourtBusiness,
            "2027-10-29",
            "Dia do Servidor Público (transferido de 28/10)",
            &art(p27, "Art. 1º"),
        ),
    ];

    // Seeded by #25 as unconfirmed suggestions; now confirmed (Art. 2º of both 2026 acts).
    for (key, on) in [("trf3-2026-04-20", "2026-04-20"), ("trf3-2026-06-05", "2026-06-05")] {
        let mut seed = t26(key, NoCourtBusiness, on, "Sem expediente", &art(p26, "Art. 2º"));
        seed.revision_reason = Some(CONFIRMED_97);
        seeds.push(seed);
    }

    // Ash Wednesday: business from 14h in SP and 13h in MS (UTC−4), the same instant, 17:00 UTC (Art. 3º).
    for (key, on, start, p, url) in [
        (
            "trf3-2026-quarta-cinzas",
            "2026-02-18",
            "2026-02-18T17:00:00Z",
            p26,
            TRF3_2026_URL,
        ),
        (
            "trf3-2027-quarta-cinzas",
            "2027-02-10",
            "2027-02-10T17:00:00Z",
            p27,
            TRF3_2027_URL,
        ),
    ] {
        let mut seed = tribunal(
            trf3,
            key,
            Active,
            PartialHours,
            on,
            on,
            "Quarta-feira de Cinzas — expediente a partir das 14h (13h em MS)",
            &format!("{p}, Art. 3º; CPC Art. 224 §1º"),
            url,
        );
        seed.fields.starts_at = Some(ts(start));
        seeds.push(seed);
    }

    let sede = &units.sede;
    let ms = &units.ms;
    let sjsp = &units.sjsp;
    let catrf3r_58 = "Portaria CATRF3R nº 48/2025, Art. 1º, alterado pela Portaria CATRF3R nº 58/2026";
    let catrf3r_59 = "Portaria CATRF3R nº 59/2026, Art. 1º";
    seeds.extend([
        // Lei Municipal 14.485/2007 Art. 10; 25/01/2026 was a Sunday and is not in Portaria CATRF3R 48/2025.
        unit_entry(trf3, sede, "trf3-2027-sede-sp-aniversario", Active, Holiday, "2027-01-25", "Aniversário da cidade de São Paulo", &format!("{catrf3r_59} (somente na sede em São Paulo); {SP_MUNICIPAL}"), TRF3_2027_URL),
        unit_entry(trf3, sede, "trf3-2026-sede-09-07", Active, Holiday, "2026-07-09", "Revolução Constitucionalista", &format!("{catrf3r_58} (somente na sede em São Paulo)"), TRF3_CATRF3R_58_URL),
        unit_entry(trf3, sede, "trf3-2027-sede-09-07", Active, Holiday, "2027-07-09", "Revolução Constitucionalista", &format!("{catrf3r_59} (somente na sede em São Paulo)"), TRF3_2027_URL),
        unit_entry(trf3, ms, "trf3-2026-ms-campo-grande", Active, Holiday, "2026-08-26", "Aniversário da cidade de Campo Grande", &format!("{catrf3r_58} (somente para a Turma Regional de MS)"), TRF3_CATRF3R_58_URL),
        unit_entry(trf3, ms, "trf3-2027-ms-campo-grande", Active, Holiday, "2027-08-26", "Aniversário da cidade de Campo Grande", &format!("{catrf3r_59} (somente para a Turma Regional de MS)"), TRF3_2027_URL),
        unit_entry(trf3, sjsp, "trf3-2026-sjsp-09-07", Active, Holiday, "2026-07-09", "Revolução Constitucionalista", "Portaria CJF3R nº 764/2025, Art. 1º (somente no Estado de São Paulo)", CJF3R_764_URL),
        unit_entry(trf3, sjsp, "trf3-2027-sjsp-09-07", Active, Holiday, "2027-07-09", "Revolução Constitucionalista", "Portaria CJF3R nº 867/2026, Art. 1º (somente no Estado de São Paulo)", CJF3R_867_URL),
        // The first instance's municipal holidays come from a Portaria DFORSP published each January; the 2027 one
        // does not exist yet (checked 2026-12-03), so the city's anniversary is a suggestion there.
        unit_entry(trf3, sp_subsecao, "trf3-2027-jfsp-sp-aniversario", Suggested, Holiday, "2027-01-25", "Aniversário da cidade de São Paulo", &format!("{SP_MUNICIPAL}. Não confirmado: a Portaria DFORSP com os feriados municipais de 2027 ainda não foi publicada"), TRF3_CALENDAR),
    ]);

    // Portaria CATRF3R 53/2026 suspended presencial business and deadlines only in the Edifício Sede, Torre Sul, a
    // narrower place than any unit we model: kept as a suggestion (seeded by #25 court-wide, now on the seat).
    let mut torre_sul = unit_entry(
        trf3,
        sede,
        "trf3-2026-03-02",
        Suggested,
        DeadlineSuspension,
        "2026-03-02",
        "Suspensão dos prazos e do expediente presencial — Edifício Sede, Torre Sul",
        "Portaria CATRF3R nº 53, de 20/02/2026, Arts. 1º e 2º (somente no Edifício Sede — Torre Sul)",
        TRF3_CATRF3R_53_URL,
    );
    torre_sul.revision_reason = Some(CONFIRMED_97);
    seeds.push(torre_sul);

    seeds
}

/// CNJ Portaria Presidência 551/2026 (retroactive, national), as republished by TJSP. Suggested only: whether it
/// binds every segment is TODO(legal) L9.
fn national_suggestions() -> Seed {
    Seed {
        key: "cnj-portaria-551-2026",
        status: CalendarEntryStatus::Suggested,
        fields: EntryFields {
            scope: CalendarScope::National,
            segment: None,
            court_id: None,
            court_unit_id: None,
            applies_to: AppliesTo::All,
            entry_type: CalendarEntryType::DeadlineSuspension,
            starts_on: d("2026-11-12"),
            ends_on: d("2026-11-13"),
            starts_at: None,
            ends_at: None,
            title: "Suspensão nacional de prazos — instabilidade do Microsoft 365".to_string(),
            legal_basis:
                "Portaria CNJ Presidência nº 551, de 13/11/2026 (texto republicado pelo TJSP) — TODO(legal) L9"
                    .to_string(),
            source_url: Some(TJSP_FEED.to_string()),
            civil_holiday: false,
        },
        revision_reason: None,
    }
}

/// Seeded holidays that are also civil holidays, so they extend extrajudicial substantive deadlines (Código Civil
/// Art. 132 §1º; owner decision 2026-12-03). Only days a state or municipal law makes a civil holiday for the whole
/// scope of the entry:
/// - 9 July, Data Magna of the State of São Paulo (Lei estadual SP 9.497/1997), on TJSP and TRT2 (both entirely in
///   the State of São Paulo) and on the TRF3 units in São Paulo;
/// - 25 January and Corpus Christi, holidays of the City of São Paulo (Lei municipal 14.485/2007, Art. 10), on units
///   limited to the city.
///
/// Statewide TJSP or court-wide TRF3 entries for Sexta-feira Santa or Corpus Christi are **not** marked: they are
/// municipal holidays that vary by city (Lei 9.093/1995, Art. 2º), so a court-wide flag would extend deadlines where
/// the day is not a civil holiday.
fn is_civil_holiday_key(key: &str) -> bool {
    key.ends_with("-data-magna")
        || key.ends_with("-sp-aniversario")
        || key.ends_with("-sp-corpus-christi")
        || key.ends_with("-sp-sexta-paixao")
        || key.ends_with("-09-07")
}

// #104: STF (J = 1) and STJ (J = 3). Read on 2026-12-03; quotations in docs/domain/court-calendar.md §9.
const RISTF_URL: &str = "https://www.stf.jus.br/arquivo/cms/legislacaoregimentointerno/anexo/ristf.pdf";
const RISTF_RECESS: &str = "RISTF, art. 78, §1º (redação da Emenda Regimental nº 50/2016): \"Constituem recesso os \
                            feriados forenses compreendidos entre os dias 20 de dezembro e 6 de janeiro, inclusive.\"";
const RISTF_VACATION: &str = "RISTF, arts. 78 (férias em janeiro e julho) e 105 (\"Não correm os prazos nos \
                              períodos de férias e recesso\")";
const STF_GDG_189: &str = "Portaria GDG nº 189, de 26/09/2025 (feriados e pontos facultativos de 2026 no STF)";
const STF_124_URL: &str =
    "https://noticias.stf.jus.br/postsnoticias/prazos-processuais-serao-suspensos-de-2-a-31-de-julho-no-stf-2/";
const STF_NEWS_URL: &str = "https://noticias.stf.jus.br/";
const STJ_CALENDAR_2026: &str = "Calendário STJ 2026 (com os feriados de 2027) e Lei 5.010/1966, Art. 62";
const STJ_CALENDAR_URL: &str = "https://www.stj.jus.br/sites/portalp/SiteAssets/midias/Calendario_STJ_2026.pdf";
const STJ_455_URL: &str = "https://www.stj.jus.br/sites/portalp/Paginas/Comunicacao/Noticias/2026/29062026-Prazos-processuais-ficam-suspensos-entre-os-dias-2-e-31-de-julho.aspx";
const STJ_941_URL: &str =
    "https://arpensp.org.br/noticia/prazos-processuais-no-tribunal-ficam-suspensos-a-partir-de-sabado-20";
const RISTJ_VACATION: &str = "RISTJ, arts. 81 (férias de 2 a 31 de janeiro e de 2 a 31 de julho) e 106 (prazos não correm \
                              nas férias); LC 35/1979, Art. 66, §1º";

/// STF: the recess (20/12–06/01, RISTF art. 78 §1º) has no court business; the January (07–31/01) and July (02–31/07)
/// férias suspend civil deadlines while the court still publishes (RISTF arts. 78 and 105; `deadline_suspension`), so
/// counting resumes on the first business day after (art. 105 §1º). Where the year's act is not published yet (2027),
/// the entry rests on the Regiment and says so. 2026 closures from Portaria GDG 189/2025 as the STF announced them.
/// No calendar year is marked complete: the STF's 2027 holidays act is not published, and the 2026 list was read from
/// the court's news, not the act.
fn stf_entries(stf: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::{Active, Suggested};
    use CalendarEntryType::{DeadlineSuspension, Holiday, NoCourtBusiness, Recess};

    let t = |key, status, kind, from, to, title: &str, basis: &str, url: &str| {
        tribunal(stf, key, status, kind, from, to, title, basis, url)
    };
    let pending = "ato do STF para 2027 ainda não publicado (verificado em 03/12/2026)";
    let regiment_2027 = format!("{RISTF_VACATION}; {pending}");
    let jan_2026 = format!("{RISTF_VACATION}; prazos suspensos até 31/01/2026, conforme divulgado pelo STF");
    let jul_2026 = format!("Portaria STF nº 124, de 08/06/2026 (Diretoria-Geral); {RISTF_VACATION}");

    let mut seeds = vec![
        t(
            "stf-2026-recesso-janeiro",
            Active,
            Recess,
            "2026-01-01",
            "2026-01-06",
            "Recesso forense",
            RISTF_RECESS,
            RISTF_URL,
        ),
        t(
            "stf-2026-ferias-janeiro",
            Active,
            DeadlineSuspension,
            "2026-01-07",
            "2026-01-31",
            "Férias coletivas — prazos cíveis suspensos",
            &jan_2026,
            RISTF_URL,
        ),
        t(
            "stf-2026-ferias-julho",
            Active,
            DeadlineSuspension,
            "2026-07-02",
            "2026-07-31",
            "Férias coletivas — prazos cíveis suspensos",
            &jul_2026,
            STF_124_URL,
        ),
        t(
            "stf-2026-recesso-dezembro",
            Active,
            Recess,
            "2026-12-20",
            "2026-12-31",
            "Recesso forense",
            RISTF_RECESS,
            RISTF_URL,
        ),
        t(
            "stf-2027-recesso-janeiro",
            Active,
            Recess,
            "2027-01-01",
            "2027-01-06",
            "Recesso forense",
            RISTF_RECESS,
            RISTF_URL,
        ),
        t(
            "stf-2027-ferias-janeiro",
            Active,
            DeadlineSuspension,
            "2027-01-07",
            "2027-01-31",
            "Férias coletivas — prazos cíveis suspensos",
            &regiment_2027,
            RISTF_URL,
        ),
        t(
            "stf-2027-ferias-julho",
            Active,
            DeadlineSuspension,
            "2027-07-02",
            "2027-07-31",
            "Férias coletivas — prazos cíveis suspensos",
            &regiment_2027,
            RISTF_URL,
        ),
        t(
            "stf-2027-recesso-dezembro",
            Active,
            Recess,
            "2027-12-20",
            "2027-12-31",
            "Recesso forense",
            RISTF_RECESS,
            RISTF_URL,
        ),
    ];

    // 2026 closures announced by the STF under Portaria GDG 189/2025 (noticias.stf.jus.br, 31/03, 03/06, 07/08 and
    // 28/10/2026). National holidays are applied by code and not repeated.
    for (key, kind, from, to, title) in [
        (
            "stf-2026-semana-santa",
            NoCourtBusiness,
            "2026-04-01",
            "2026-04-03",
            "Semana Santa",
        ),
        (
            "stf-2026-corpus-christi",
            NoCourtBusiness,
            "2026-06-04",
            "2026-06-05",
            "Corpus Christi e ponto facultativo",
        ),
        (
            "stf-2026-08-10",
            NoCourtBusiness,
            "2026-08-10",
            "2026-08-10",
            "Ponto facultativo",
        ),
        (
            "stf-2026-dia-do-advogado",
            Holiday,
            "2026-08-11",
            "2026-08-11",
            "Dia do Advogado e criação dos cursos jurídicos",
        ),
        (
            "stf-2026-dia-do-servidor",
            NoCourtBusiness,
            "2026-10-30",
            "2026-10-30",
            "Dia do Servidor Público (transferido de 28/10)",
        ),
    ] {
        seeds.push(t(key, Active, kind, from, to, title, STF_GDG_189, STF_NEWS_URL));
    }

    // 2027: Lei 5.010/1966 Art. 62 days the #81 round-2 decision (H4) applies to the STF, as suggestions until the
    // STF publishes its 2027 act. TODO(legal): H4 applies Art. 62 to the STF; the engine does not (spike 0092).
    let art_62 = format!("Lei 5.010/1966, Art. 62 (decisão H4 da 2ª rodada do #81); {pending}");
    for (key, from, to, title) in [
        ("stf-2027-carnaval", "2027-02-08", "2027-02-09", "Carnaval"),
        ("stf-2027-semana-santa", "2027-03-24", "2027-03-26", "Semana Santa"),
        (
            "stf-2027-dia-do-advogado",
            "2027-08-11",
            "2027-08-11",
            "Dia do Advogado e criação dos cursos jurídicos",
        ),
        (
            "stf-2027-todos-os-santos",
            "2027-11-01",
            "2027-11-01",
            "Todos os Santos",
        ),
        ("stf-2027-dia-da-justica", "2027-12-08", "2027-12-08", "Dia da Justiça"),
    ] {
        seeds.push(t(key, Suggested, Holiday, from, to, title, &art_62, RISTF_URL));
    }

    seeds
}

/// STJ: the recess (20/12–06/01) and the Art. 62 days are applied by code (Lei 5.010/1966, #98). Seeded here: the
/// January (07–31/01) and July (02–31/07) férias as deadline suspensions (RISTJ arts. 81 and 106; LC 35/1979 Art. 66
/// §1º; Portarias STJ/GP 941/2025 and 455/2026) and Corpus Christi, the only day of the STJ calendar the code does
/// not know.
fn stj_entries(stj: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::Active;
    use CalendarEntryType::{DeadlineSuspension, NoCourtBusiness};

    let t = |key, kind, from, to, title: &str, basis: &str, url: &str| {
        tribunal(stj, key, Active, kind, from, to, title, basis, url)
    };
    let pending = "portaria do STJ ainda não publicada (verificado em 03/12/2026)";
    let regiment_2027 = format!("{RISTJ_VACATION}; {pending}");
    vec![
        t(
            "stj-2026-ferias-janeiro",
            DeadlineSuspension,
            "2026-01-07",
            "2026-01-31",
            "Férias forenses — prazos suspensos",
            &format!("Portaria STJ/GP nº 941/2025 (prazos suspensos de 20/12/2025 a 31/01/2026); {RISTJ_VACATION}"),
            STJ_941_URL,
        ),
        t(
            "stj-2026-ferias-julho",
            DeadlineSuspension,
            "2026-07-02",
            "2026-07-31",
            "Férias forenses — prazos suspensos",
            &format!("Portaria STJ/GP nº 455/2026; {RISTJ_VACATION}"),
            STJ_455_URL,
        ),
        t(
            "stj-2027-ferias-janeiro",
            DeadlineSuspension,
            "2027-01-07",
            "2027-01-31",
            "Férias forenses — prazos suspensos",
            &regiment_2027,
            STJ_CALENDAR_URL,
        ),
        t(
            "stj-2027-ferias-julho",
            DeadlineSuspension,
            "2027-07-02",
            "2027-07-31",
            "Férias forenses — prazos suspensos",
            &regiment_2027,
            STJ_CALENDAR_URL,
        ),
        t(
            "stj-2026-corpus-christi",
            NoCourtBusiness,
            "2026-06-04",
            "2026-06-04",
            "Corpus Christi",
            STJ_CALENDAR_2026,
            STJ_CALENDAR_URL,
        ),
        t(
            "stj-2027-corpus-christi",
            NoCourtBusiness,
            "2027-05-27",
            "2027-05-27",
            "Corpus Christi",
            STJ_CALENDAR_2026,
            STJ_CALENDAR_URL,
        ),
    ]
}
