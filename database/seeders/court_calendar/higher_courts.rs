//! Higher courts (#102, #104): STF (1.00), STJ (3.00), TST (5.00), TSE (6.00) and STM (7.00).
//!
//! Lei 5.010/1966 Art. 62 (Carnaval, Semana Santa, 11/08, 01/11, 08/12, 20/12–06/01) is applied by code to all five
//! courts, so those days are not duplicated here except where a specific regimental/administrative act is recorded.
//! Only STJ and TST have complete annual acts transcribed for 2026 and 2027; STF, TSE and STM stay without
//! `court_calendar_years` rows so `court_calendar_year_missing` remains honest.

use crate::models::calendar_entry::CalendarEntryStatus;
use crate::models::court::Court;
use crate::support::deadlines::CalendarEntryType;

use super::{Seed, calendar_year, court, entry, tribunal, ts};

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

const TST_ACT_2026: &str = "Ato Conjunto TST.CSJT.GP nº 61, de 17/10/2025; Lei 5.010/1966, Art. 62";
const TST_ACT_2027: &str =
    "Ato Conjunto TST.CSJT.GP nº 63, de 06/11/2026; Ato Conjunto TST.CSJT.GP nº 82/2026; Lei 5.010/1966, Art. 62";
const TST_ACT_82_2026: &str =
    "Ato Conjunto TST.CSJT.GP nº 82/2026 (suspensão complementar de prazos na Justiça do Trabalho)";
const TST_CALENDAR_URL: &str = "https://www.tst.jus.br/calendario";

const TSE_PORTARIA_732: &str = "Portaria TSE nº 732/2026; Lei 5.010/1966, Art. 62, I";
const TSE_SUSPENSION_732: &str =
    "Portaria TSE nº 732/2026; CPC Art. 220; Res. TSE nº 23.478/2016 (ressalvadas exceções do período eleitoral)";
const TSE_URL: &str = "https://www.tse.jus.br/servicos-judiciais/calendario";
const STM_URL: &str = "https://www.stm.jus.br/servicos-stm/calendario";

pub(super) async fn seed() -> laravel::Result<()> {
    let stf = court(1, 0, "STF", "Supremo Tribunal Federal", Some("DF")).await?;
    let stj = court(3, 0, "STJ", "Superior Tribunal de Justiça", Some("DF")).await?;
    let tst = court(5, 0, "TST", "Tribunal Superior do Trabalho", Some("DF")).await?;
    let tse = court(6, 0, "TSE", "Tribunal Superior Eleitoral", Some("DF")).await?;
    let stm = court(7, 0, "STM", "Superior Tribunal Militar", Some("DF")).await?;

    calendar_year(&stj, 2026, STJ_CALENDAR_2026).await?;
    calendar_year(&stj, 2027, STJ_CALENDAR_2026).await?;
    calendar_year(&tst, 2026, TST_ACT_2026).await?;
    calendar_year(&tst, 2027, TST_ACT_2027).await?;

    let all = stf_entries(&stf)
        .into_iter()
        .chain(stj_entries(&stj))
        .chain(tst_entries(&tst))
        .chain(tse_entries(&tse))
        .chain(stm_entries(&stm));

    for seed in all {
        entry(seed).await?;
    }

    Ok(())
}

fn stf_entries(stf: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::Active;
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

    seeds
}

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

/// TST (5.00), complete for 2026 and 2027 (#102). Lei 5.010/1966 Art. 62 days are applied by code; only court-specific
/// days from Atos Conjuntos TST.CSJT.GP 61/2025, 63/2026 and 82/2026 are seeded here.
fn tst_entries(tst: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::Active;
    use CalendarEntryType::{DeadlineSuspension, NoCourtBusiness, PartialHours};

    let t = |key, kind, from, to, title: &str, basis: &str| {
        tribunal(tst, key, Active, kind, from, to, title, basis, TST_CALENDAR_URL)
    };
    let a26 = "Ato Conjunto TST.CSJT.GP nº 61, de 17/10/2025";
    let a27 = "Ato Conjunto TST.CSJT.GP nº 63, de 06/11/2026";

    let mut seeds = vec![
        t(
            "tst-2026-04-20",
            NoCourtBusiness,
            "2026-04-20",
            "2026-04-20",
            "Ponto facultativo / suspensão do expediente",
            a26,
        ),
        t(
            "tst-2026-corpus-christi",
            NoCourtBusiness,
            "2026-06-04",
            "2026-06-04",
            "Corpus Christi",
            a26,
        ),
        t(
            "tst-2026-06-05",
            NoCourtBusiness,
            "2026-06-05",
            "2026-06-05",
            "Ponto facultativo / suspensão do expediente",
            a26,
        ),
        t(
            "tst-2026-08-10",
            NoCourtBusiness,
            "2026-08-10",
            "2026-08-10",
            "Ponto facultativo / suspensão do expediente",
            a26,
        ),
        t(
            "tst-2026-dia-do-servidor",
            NoCourtBusiness,
            "2026-10-30",
            "2026-10-30",
            "Dia do Servidor Público (transferido de 28/10)",
            a26,
        ),
        t(
            "tst-2026-12-07",
            NoCourtBusiness,
            "2026-12-07",
            "2026-12-07",
            "Ponto facultativo / suspensão do expediente",
            a26,
        ),
        t(
            "tst-2027-prazos-janeiro",
            DeadlineSuspension,
            "2027-01-21",
            "2027-01-22",
            "Suspensão dos prazos processuais na Justiça do Trabalho",
            TST_ACT_82_2026,
        ),
        t(
            "tst-2027-corpus-christi",
            NoCourtBusiness,
            "2027-05-27",
            "2027-05-27",
            "Corpus Christi",
            a27,
        ),
        t(
            "tst-2027-05-28",
            NoCourtBusiness,
            "2027-05-28",
            "2027-05-28",
            "Ponto facultativo / suspensão do expediente",
            a27,
        ),
        t(
            "tst-2027-09-06",
            NoCourtBusiness,
            "2027-09-06",
            "2027-09-06",
            "Ponto facultativo / suspensão do expediente",
            a27,
        ),
        t(
            "tst-2027-10-11",
            NoCourtBusiness,
            "2027-10-11",
            "2027-10-11",
            "Ponto facultativo / suspensão do expediente",
            a27,
        ),
        t(
            "tst-2027-dia-do-servidor",
            NoCourtBusiness,
            "2027-10-29",
            "2027-10-29",
            "Dia do Servidor Público (transferido de 28/10)",
            a27,
        ),
    ];

    for (key, on, start, basis) in [
        ("tst-2026-quarta-cinzas", "2026-02-18", "2026-02-18T17:00:00Z", a26),
        ("tst-2027-quarta-cinzas", "2027-02-10", "2027-02-10T17:00:00Z", a27),
    ] {
        let mut seed = t(
            key,
            PartialHours,
            on,
            on,
            "Quarta-feira de Cinzas — expediente a partir das 14h",
            &format!("{basis}; CPC Art. 224 §1º"),
        );
        seed.fields.starts_at = Some(ts(start));
        seeds.push(seed);
    }

    seeds
}

/// TSE (6.00): Lei 5.010/1966 Art. 62 is applied by code. Portaria TSE 732/2026 recess and January 2027 deadline
/// suspension (subject to electoral-period exceptions) are recorded as Active; Corpus Christi and Dia do Servidor stay
/// Suggested until the full annual act is transcribed (TODO(legal)).
fn tse_entries(tse: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::{Active, Suggested};
    use CalendarEntryType::{DeadlineSuspension, NoCourtBusiness, Recess};

    vec![
        tribunal(
            tse,
            "tse-2026-recesso-portaria-732",
            Active,
            Recess,
            "2026-12-20",
            "2027-01-06",
            "Recesso forense",
            TSE_PORTARIA_732,
            TSE_URL,
        ),
        tribunal(
            tse,
            "tse-2027-suspensao-portaria-732",
            Active,
            DeadlineSuspension,
            "2027-01-07",
            "2027-01-31",
            "Suspensão dos prazos processuais (ressalvadas exceções do período eleitoral)",
            TSE_SUSPENSION_732,
            TSE_URL,
        ),
        tribunal(
            tse,
            "tse-2026-corpus-christi",
            Suggested,
            NoCourtBusiness,
            "2026-06-04",
            "2026-06-04",
            "Corpus Christi (aguardando confirmação do ato anual do TSE)",
            "Ponto facultativo usual no TSE — TODO(legal): confirmar portaria anual de 2026",
            TSE_URL,
        ),
        tribunal(
            tse,
            "tse-2026-dia-do-servidor",
            Suggested,
            NoCourtBusiness,
            "2026-10-30",
            "2026-10-30",
            "Dia do Servidor Público (aguardando confirmação do ato anual do TSE)",
            "Ponto facultativo usual no TSE — TODO(legal): confirmar portaria anual de 2026",
            TSE_URL,
        ),
        tribunal(
            tse,
            "tse-2027-corpus-christi",
            Suggested,
            NoCourtBusiness,
            "2027-05-27",
            "2027-05-27",
            "Corpus Christi (aguardando confirmação do ato anual do TSE)",
            "Ponto facultativo usual no TSE — TODO(legal): confirmar portaria anual de 2027",
            TSE_URL,
        ),
        tribunal(
            tse,
            "tse-2027-dia-do-servidor",
            Suggested,
            NoCourtBusiness,
            "2027-10-29",
            "2027-10-29",
            "Dia do Servidor Público (aguardando confirmação do ato anual do TSE)",
            "Ponto facultativo usual no TSE — TODO(legal): confirmar portaria anual de 2027",
            TSE_URL,
        ),
    ]
}

/// STM (7.00): Lei 5.010/1966 Art. 62 is applied by code. Movable points stay Suggested until full annual act
/// transcription (TODO(legal)).
fn stm_entries(stm: &Court) -> Vec<Seed> {
    use CalendarEntryStatus::Suggested;
    use CalendarEntryType::NoCourtBusiness;

    vec![
        tribunal(
            stm,
            "stm-2026-corpus-christi",
            Suggested,
            NoCourtBusiness,
            "2026-06-04",
            "2026-06-04",
            "Corpus Christi (aguardando confirmação do ato anual do STM)",
            "Ponto facultativo usual no STM — TODO(legal): confirmar portaria anual de 2026",
            STM_URL,
        ),
        tribunal(
            stm,
            "stm-2026-dia-do-servidor",
            Suggested,
            NoCourtBusiness,
            "2026-10-30",
            "2026-10-30",
            "Dia do Servidor Público (aguardando confirmação do ato anual do STM)",
            "Ponto facultativo usual no STM — TODO(legal): confirmar portaria anual de 2026",
            STM_URL,
        ),
        tribunal(
            stm,
            "stm-2027-corpus-christi",
            Suggested,
            NoCourtBusiness,
            "2027-05-27",
            "2027-05-27",
            "Corpus Christi (aguardando confirmação do ato anual do STM)",
            "Ponto facultativo usual no STM — TODO(legal): confirmar portaria anual de 2027",
            STM_URL,
        ),
        tribunal(
            stm,
            "stm-2027-dia-do-servidor",
            Suggested,
            NoCourtBusiness,
            "2027-10-29",
            "2027-10-29",
            "Dia do Servidor Público (aguardando confirmação do ato anual do STM)",
            "Ponto facultativo usual no STM — TODO(legal): confirmar portaria anual de 2027",
            STM_URL,
        ),
    ]
}
