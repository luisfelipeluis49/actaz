//! Court calendar reference data (#25): TJSP, TRF3 and TRT2 only (owner decision, spike 0008).
//!
//! Idempotent: courts are matched by `J.TR`, units by external code, entries by `(import_source = "seed", key)`.
//! Existing rows are never updated; a corrected entry needs a new key or a firm revision. Dates the engine already
//! applies by statute (national holidays, Lei 5.010/1966 Art. 62 for J = 4, and the Art. 220 CPC window) are not
//! seeded. Sources: docs/spikes/0008-court-calendar-sources.md §2 and §8 (checked 2026-12-02).

use laravel::model::create;
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::models::calendar_entry::{
    AppliesTo, CalendarEntry, CalendarEntryStatus, CalendarScope, EntryFields, insert_revision,
};
use crate::models::court::{Court, CourtCalendarYear, CourtUnit};
use crate::models::deadline_review::recalculate_for_entry_change;
use crate::support::deadlines::CalendarEntryType;

pub const SEED_SOURCE: &str = "seed";

const TJSP_FEED: &str = "https://www.tjsp.jus.br/CanaisComunicacao/Feriados/ExpedienteForense";
const TRT2_CALENDAR: &str = "https://ww2.trt2.jus.br/servicos/agenda/feriados-e-suspensoes-de-expediente";
const TRF3_CALENDAR: &str = "https://www.trf3.jus.br/seju/calendario-dos-feriados";
const PROV_2026: &str = "Provimento CSM nº 2.813/2025 (DJE 25/11/2025)";
const PROV_2027: &str = "Provimento CSM nº 2.850/2026 (DEJESP 17/11/2026)";

pub async fn seed() -> laravel::Result<()> {
    let tjsp = court(8, 26, "TJSP", "Tribunal de Justiça do Estado de São Paulo", Some("SP")).await?;
    let trf3 = court(4, 3, "TRF3", "Tribunal Regional Federal da 3ª Região", None).await?;
    let trt2 = court(5, 2, "TRT2", "Tribunal Regional do Trabalho da 2ª Região", Some("SP")).await?;
    let sao_paulo = CourtUnit::find_or_create_comarca(&tjsp, "Comarca de São Paulo", "7066").await?;

    calendar_year(
        &tjsp,
        2026,
        &format!("{PROV_2026}, alterado pelo Provimento CSM nº 2.845/2026"),
    )
    .await?;
    calendar_year(&tjsp, 2027, PROV_2027).await?;

    for seed in tjsp_entries(&tjsp, &sao_paulo) {
        entry(seed).await?;
    }
    for seed in trt2_entries(&trt2) {
        entry(seed).await?;
    }
    for seed in trf3_suggestions(&trf3) {
        entry(seed).await?;
    }
    entry(national_suggestions()).await?;

    Ok(())
}

struct Seed {
    key: &'static str,
    status: CalendarEntryStatus,
    fields: EntryFields,
}

async fn court(
    segment: i32,
    tribunal_code: i32,
    acronym: &str,
    name: &str,
    state: Option<&str>,
) -> laravel::Result<Court> {
    if let Some(existing) = Court::query()
        .filter(Court::segment.eq(segment) & Court::tribunal_code.eq(tribunal_code))
        .first()
        .await?
    {
        return Ok(existing);
    }

    create!(Court {
        segment,
        tribunal_code,
        acronym: acronym.to_string(),
        name: name.to_string(),
        state: state.map(ToString::to_string),
    })
    .await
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
    let exists = CalendarEntry::query()
        .filter(CalendarEntry::firm_id.is_null() & CalendarEntry::import_source.eq(SEED_SOURCE))
        .filter(CalendarEntry::import_external_id.eq(seed.key))
        .first()
        .await?;
    if exists.is_some() {
        return Ok(());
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
        },
    }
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
        },
    });

    seeds
}

/// TRT2 entries read on its official calendar page (spike 0008 §2.3). The year is not marked complete: the full
/// 2026 and 2027 lists were not confirmed, so deadlines keep the "calendar not configured" warning.
fn trt2_entries(trt2: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::Active;

    vec![
        tribunal(
            trt2,
            "trt2-2026-todos-os-santos",
            Active,
            CalendarEntryType::Holiday,
            "2026-11-01",
            "2026-11-01",
            "Dia de Todos os Santos em todos os órgãos do TRT da 2ª Região",
            "Calendário oficial do TRT2 (feriados e suspensões de expediente) — TODO(legal) L2",
            TRT2_CALENDAR,
        ),
        tribunal(
            trt2,
            "trt2-2026-recesso",
            Active,
            CalendarEntryType::Recess,
            "2026-12-20",
            "2027-01-06",
            "Recesso forense",
            "Calendário oficial do TRT2; Portaria GP nº 19/2026 (não confirmada) — TODO(legal) L2",
            TRT2_CALENDAR,
        ),
    ]
}

/// TRF3 hosts were unreachable during the spike, so its data is seeded as suggestions only (owner decision).
/// The Art. 62 days (Carnaval, Holy Week, 11/08, 01/11, 08/12, 20/12–06/01) are already applied by code for J = 4.
fn trf3_suggestions(trf3: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::Suggested;
    use CalendarEntryType::{DeadlineSuspension, NoCourtBusiness};

    let unconfirmed = "Não confirmado: servidores do TRF3 inacessíveis em 02/12/2026; reverificar antes de aprovar";
    vec![
        tribunal(
            trf3,
            "trf3-2026-03-02",
            Suggested,
            DeadlineSuspension,
            "2026-03-02",
            "2026-03-02",
            "Suspensão de prazos",
            &format!("Portaria CATRF3R nº 53/2026. {unconfirmed}"),
            TRF3_CALENDAR,
        ),
        tribunal(
            trf3,
            "trf3-2026-04-20",
            Suggested,
            NoCourtBusiness,
            "2026-04-20",
            "2026-04-20",
            "Sem expediente forense",
            &format!("Portaria CATRF3R nº 48/2025. {unconfirmed}"),
            TRF3_CALENDAR,
        ),
        tribunal(
            trf3,
            "trf3-2026-06-05",
            Suggested,
            NoCourtBusiness,
            "2026-06-05",
            "2026-06-05",
            "Sem expediente forense",
            &format!("Portaria CATRF3R nº 48/2025. {unconfirmed}"),
            TRF3_CALENDAR,
        ),
    ]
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
        },
    }
}
