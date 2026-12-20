//! Additional regional and state courts (#102): TJRJ (8.19), TJMG (8.13), TJRS (8.21), TRF1 (4.01), TRF2 (4.02),
//! TRF4 (4.04), TRT1 (5.01), TRT3 (5.03), TRT4 (5.04) and TRT15 (5.15).
//!
//! None of these courts have `court_calendar_years` marked complete until their entire annual holiday/ponto
//! facultativo act is transcribed, so `court_calendar_year_missing` stays honest. Confirmed statutory/regimental
//! recesses, state civil holidays, and segment-wide suspensions (e.g. Ato Conjunto TST.CSJT.GP nº 82/2026) are seeded.

use crate::models::calendar_entry::CalendarEntryStatus;
use crate::models::court::Court;
use crate::support::deadlines::CalendarEntryType;

use super::{Seed, court, entry, tribunal};

const TJRJ_URL: &str = "https://www.tjrj.jus.br/calendario-judicial";
const TJMG_URL: &str = "https://www.tjmg.jus.br/portal-tjmg/servicos/calendario-forense/";
const TJRS_URL: &str = "https://www.tjrs.jus.br/novo/institucional/calendario-forense/";
const TRF1_URL: &str = "https://www.trf1.jus.br/trf1/processual/feriados-e-suspensoes";
const TRF2_URL: &str = "https://www10.trf2.jus.br/portal/feriados-e-suspensoes-de-prazos/";
const TRF4_URL: &str = "https://www.trf4.jus.br/trf4/controlador.php?acao=pagina_visualizar&id_pagina=2147";
const TRT1_URL: &str = "https://www.trt1.jus.br/web/guest/feriados";
const TRT3_URL: &str = "https://portal.trt3.jus.br/internet/servicos/calendario-forense";
const TRT4_URL: &str = "https://www.trt4.jus.br/portais/trt4/calendario-forense";
const TRT15_URL: &str = "https://trt15.jus.br/servicos/calendario-forense";

const TST_ACT_82_2026: &str =
    "Ato Conjunto TST.CSJT.GP nº 82/2026 (suspensão complementar de prazos na Justiça do Trabalho)";
const RJ_SAO_JORGE_LAW: &str = "Lei Estadual RJ nº 5.198/2008 (Dia de São Jorge — feriado civil estadual)";
const RS_FARROUPILHA_LAW: &str =
    "Constituição do Estado do RS, Art. 6º, parágrafo único; Lei Estadual RS nº 9.093/1995 (Revolução Farroupilha)";
const SP_DATA_MAGNA_LAW: &str = "Lei Estadual SP nº 9.497/1997 (Data Magna do Estado de São Paulo — TODO(legal) L11)";

pub(super) async fn seed() -> laravel::Result<()> {
    let tjrj = court(
        8,
        19,
        "TJRJ",
        "Tribunal de Justiça do Estado do Rio de Janeiro",
        Some("RJ"),
    )
    .await?;
    let tjmg = court(
        8,
        13,
        "TJMG",
        "Tribunal de Justiça do Estado de Minas Gerais",
        Some("MG"),
    )
    .await?;
    let tjrs = court(
        8,
        21,
        "TJRS",
        "Tribunal de Justiça do Estado do Rio Grande do Sul",
        Some("RS"),
    )
    .await?;
    let trf1 = court(4, 1, "TRF1", "Tribunal Regional Federal da 1ª Região", None).await?;
    let trf2 = court(4, 2, "TRF2", "Tribunal Regional Federal da 2ª Região", None).await?;
    let trf4 = court(4, 4, "TRF4", "Tribunal Regional Federal da 4ª Região", None).await?;
    let trt1 = court(5, 1, "TRT1", "Tribunal Regional do Trabalho da 1ª Região", Some("RJ")).await?;
    let trt3 = court(5, 3, "TRT3", "Tribunal Regional do Trabalho da 3ª Região", Some("MG")).await?;
    let trt4 = court(5, 4, "TRT4", "Tribunal Regional do Trabalho da 4ª Região", Some("RS")).await?;
    let trt15 = court(
        5,
        15,
        "TRT15",
        "Tribunal Regional do Trabalho da 15ª Região",
        Some("SP"),
    )
    .await?;

    let mut seeds = Vec::new();
    seeds.extend(tjrj_entries(&tjrj));
    seeds.extend(tjmg_entries(&tjmg));
    seeds.extend(tjrs_entries(&tjrs));
    seeds.extend(trf1_entries(&trf1));
    seeds.extend(trf2_entries(&trf2));
    seeds.extend(trf4_entries(&trf4));
    seeds.extend(trt_regional_entries(
        &trt1,
        "trt1",
        TRT1_URL,
        Some(("rj-sao-jorge", "04-23", "Dia de São Jorge", RJ_SAO_JORGE_LAW)),
    ));
    seeds.extend(trt_regional_entries(&trt3, "trt3", TRT3_URL, None));
    seeds.extend(trt_regional_entries(
        &trt4,
        "trt4",
        TRT4_URL,
        Some((
            "rs-farroupilha",
            "09-20",
            "Revolução Farroupilha (Dia do Gaúcho)",
            RS_FARROUPILHA_LAW,
        )),
    ));
    seeds.extend(trt_regional_entries(
        &trt15,
        "trt15",
        TRT15_URL,
        Some((
            "sp-data-magna",
            "07-09",
            "Data Magna do Estado de São Paulo",
            SP_DATA_MAGNA_LAW,
        )),
    ));

    for seed in seeds {
        entry(seed).await?;
    }

    Ok(())
}

fn recess_windows(court: &Court, prefix: &str, basis: &str, url: &str) -> Vec<Seed> {
    use CalendarEntryStatus::Active;
    use CalendarEntryType::Recess;

    [
        ("2026-recesso-janeiro", "2026-01-01", "2026-01-06"),
        ("2026-recesso-dezembro", "2026-12-20", "2026-12-31"),
        ("2027-recesso-janeiro", "2027-01-01", "2027-01-06"),
        ("2027-recesso-dezembro", "2027-12-20", "2027-12-31"),
    ]
    .into_iter()
    .map(|(suffix, from, to)| {
        tribunal(
            court,
            format!("{prefix}-{suffix}"),
            Active,
            Recess,
            from,
            to,
            "Recesso forense",
            basis,
            url,
        )
    })
    .collect()
}

fn tjrj_entries(tjrj: &Court) -> Vec<Seed> {
    let basis = "Ato Normativo Conjunto TJ/CGJ/2VP nº 17/2026; Ato Executivo TJRJ nº 173/2026";
    let mut seeds = recess_windows(tjrj, "tjrj", basis, TJRJ_URL);
    for year in [2026, 2027] {
        let on = format!("{year}-04-23");
        seeds.push(
            tribunal(
                tjrj,
                format!("tjrj-{year}-sao-jorge"),
                CalendarEntryStatus::Active,
                CalendarEntryType::Holiday,
                &on,
                &on,
                "Dia de São Jorge",
                RJ_SAO_JORGE_LAW,
                TJRJ_URL,
            )
            .with_civil_holiday(),
        );
    }
    seeds
}

fn tjmg_entries(tjmg: &Court) -> Vec<Seed> {
    let basis = "Portaria Conjunta TJMG nº 1.891/PR/2026; Resolução TJMG nº 969/2021";
    recess_windows(tjmg, "tjmg", basis, TJMG_URL)
}

fn tjrs_entries(tjrs: &Court) -> Vec<Seed> {
    let basis = "Ato TJRS nº 013/2024-OE";
    let mut seeds = recess_windows(tjrs, "tjrs", basis, TJRS_URL);
    for year in [2026, 2027] {
        let on = format!("{year}-09-20");
        seeds.push(
            tribunal(
                tjrs,
                format!("tjrs-{year}-farroupilha"),
                CalendarEntryStatus::Active,
                CalendarEntryType::Holiday,
                &on,
                &on,
                "Revolução Farroupilha (Dia do Gaúcho)",
                RS_FARROUPILHA_LAW,
                TJRS_URL,
            )
            .with_civil_holiday(),
        );
    }
    seeds
}

fn trf1_entries(trf1: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::{Active, Suggested};
    use CalendarEntryType::NoCourtBusiness;

    vec![
        tribunal(
            trf1,
            "trf1-2026-corpus-christi",
            Active,
            NoCourtBusiness,
            "2026-06-04",
            "2026-06-04",
            "Corpus Christi",
            "Portaria Presi TRF1 nº 592/2026",
            TRF1_URL,
        ),
        tribunal(
            trf1,
            "trf1-2027-corpus-christi",
            Suggested,
            NoCourtBusiness,
            "2027-05-27",
            "2027-05-27",
            "Corpus Christi (aguardando confirmação do ato anual do TRF1)",
            "Ponto facultativo usual no TRF1 — TODO(legal): confirmar portaria anual de 2027",
            TRF1_URL,
        ),
    ]
}

fn trf2_entries(trf2: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::Suggested;
    use CalendarEntryType::NoCourtBusiness;

    vec![
        tribunal(
            trf2,
            "trf2-2026-corpus-christi",
            Suggested,
            NoCourtBusiness,
            "2026-06-04",
            "2026-06-04",
            "Corpus Christi (aguardando confirmação do ato anual do TRF2)",
            "Ponto facultativo usual no TRF2 — TODO(legal): confirmar portaria anual de 2026",
            TRF2_URL,
        ),
        tribunal(
            trf2,
            "trf2-2027-corpus-christi",
            Suggested,
            NoCourtBusiness,
            "2027-05-27",
            "2027-05-27",
            "Corpus Christi (aguardando confirmação do ato anual do TRF2)",
            "Ponto facultativo usual no TRF2 — TODO(legal): confirmar portaria anual de 2027",
            TRF2_URL,
        ),
    ]
}

fn trf4_entries(trf4: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::{Active, Suggested};
    use CalendarEntryType::{NoCourtBusiness, Recess};

    vec![
        tribunal(
            trf4,
            "trf4-2026-recesso-ritrf4",
            Active,
            Recess,
            "2026-12-20",
            "2027-01-06",
            "Recesso forense",
            "RITRF4, Art. 126; Lei 5.010/1966, Art. 62, I",
            TRF4_URL,
        ),
        tribunal(
            trf4,
            "trf4-2026-corpus-christi",
            Suggested,
            NoCourtBusiness,
            "2026-06-04",
            "2026-06-04",
            "Corpus Christi (aguardando confirmação do ato anual do TRF4)",
            "Ponto facultativo usual no TRF4 — TODO(legal): confirmar portaria anual de 2026",
            TRF4_URL,
        ),
        tribunal(
            trf4,
            "trf4-2027-corpus-christi",
            Suggested,
            NoCourtBusiness,
            "2027-05-27",
            "2027-05-27",
            "Corpus Christi (aguardando confirmação do ato anual do TRF4)",
            "Ponto facultativo usual no TRF4 — TODO(legal): confirmar portaria anual de 2027",
            TRF4_URL,
        ),
    ]
}

fn trt_regional_entries(
    court: &Court,
    prefix: &str,
    url: &str,
    state_holiday: Option<(&str, &str, &str, &str)>,
) -> Vec<Seed> {
    let mut seeds = recess_windows(court, prefix, "Lei 5.010/1966, Art. 62, I; Resolução CSJT", url);
    seeds.push(tribunal(
        court,
        format!("{prefix}-2027-prazos-janeiro"),
        CalendarEntryStatus::Active,
        CalendarEntryType::DeadlineSuspension,
        "2027-01-21",
        "2027-01-22",
        "Suspensão dos prazos processuais na Justiça do Trabalho",
        TST_ACT_82_2026,
        url,
    ));

    if let Some((slug, mm_dd, title, law)) = state_holiday {
        for year in [2026, 2027] {
            let on = format!("{year}-{mm_dd}");
            seeds.push(
                tribunal(
                    court,
                    format!("{prefix}-{year}-{slug}"),
                    CalendarEntryStatus::Active,
                    CalendarEntryType::Holiday,
                    &on,
                    &on,
                    title,
                    law,
                    url,
                )
                .with_civil_holiday(),
            );
        }
    }

    seeds
}
