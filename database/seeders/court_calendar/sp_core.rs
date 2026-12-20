//! Core São Paulo courts (#25, #97, #102): TJSP (8.26), TRF3 (4.03), TRT2 (5.02), CNJ national suggestions,
//! DFORSP first-instance subseções, and fórum-level child units (#81 I9).

use crate::models::calendar_entry::{AppliesTo, CalendarEntryStatus, CalendarScope, EntryFields};
use crate::models::court::{Court, CourtUnit};
use crate::support::deadlines::CalendarEntryType;

use super::{Seed, calendar_year, court, d, entry, tribunal, ts, unit, unit_entry};

pub(super) const TJSP_FEED: &str = "https://www.tjsp.jus.br/CanaisComunicacao/Feriados/ExpedienteForense";
const TRT2_CALENDAR: &str = "https://ww2.trt2.jus.br/servicos/agenda/feriados-e-suspensoes-de-expediente";
const TRF3_CALENDAR: &str = "https://www.trf3.jus.br/seju/calendario-dos-feriados";
const DFORSP_URL: &str = "https://www.jfsp.jus.br/servicos-judiciais/calendarios-dos-feriados/";
const PROV_2026: &str = "Provimento CSM nº 2.813/2025 (DJE 25/11/2025)";
const PROV_2027: &str = "Provimento CSM nº 2.850/2026 (DEJESP 17/11/2026)";

pub(super) const TRT2_GP_2026: &str = "Portaria GP nº 50, de 02/10/2025 (DEJT-2 Adm. nº 4322, 03/10/2025)";
pub(super) const TRT2_GP_2026_URL: &str = "https://basis.trt2.jus.br/handle/123456789/17686";
pub(super) const TRT2_GP_2027: &str = "Portaria GP nº 19, de 12/08/2026 (DEJT-2 Adm. nº 4537, 14/08/2026)";
pub(super) const TRT2_GP_2027_URL: &str = "https://basis.trt2.jus.br/handle/123456789/18580";
const TRT2_GPCR_2026: &str = "Portaria GP/CR nº 15, de 28/10/2025 (DEJT-2 Adm. nº 4340, 29/10/2025), Art. 1º";
const TRT2_GPCR_2026_URL: &str = "https://basis.trt2.jus.br/handle/123456789/17736";
const TRT2_GPCR_2027: &str = "Portaria GP/CR nº 30, de 19/11/2026 (DEJT-2 Adm. nº 4591, 23/11/2026), Art. 1º";
const TRT2_GPCR_2027_URL: &str = "https://basis.trt2.jus.br/handle/123456789/18973";
const SP_MUNICIPAL: &str = "Lei Municipal de São Paulo nº 14.485/2007, Art. 10";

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

const CONFIRMED_97: &str = "Confirmado no ato oficial do tribunal, lido em 03/12/2026 (#97)";
const FORUM_SCOPED_102: &str = "Escopo restringido à unidade de fórum Edifício Sede — Torre Sul (#102, #81 I9)";

struct Trf3Units {
    sede: CourtUnit,
    torre_sul: CourtUnit,
    ms: CourtUnit,
    sjsp: CourtUnit,
    sp_subsecao: CourtUnit,
}

pub(super) async fn seed() -> laravel::Result<(Court, Court)> {
    let tjsp = court(8, 26, "TJSP", "Tribunal de Justiça do Estado de São Paulo", Some("SP")).await?;
    let trf3 = court(4, 3, "TRF3", "Tribunal Regional Federal da 3ª Região", None).await?;
    let trt2 = court(5, 2, "TRT2", "Tribunal Regional do Trabalho da 2ª Região", Some("SP")).await?;
    let sao_paulo = CourtUnit::find_or_create_comarca(&tjsp, "Comarca de São Paulo", "7066").await?;

    let sede = unit(&trf3, None, "other", "Sede do Tribunal em São Paulo", "trf3-sede-sp").await?;
    let torre_sul = unit(
        &trf3,
        Some(sede.id),
        "forum",
        "Edifício Sede — Torre Sul",
        "trf3-sede-torre-sul",
    )
    .await?;
    let ms = unit(
        &trf3,
        None,
        "turma",
        "Turma Regional de Mato Grosso do Sul",
        "trf3-turma-ms",
    )
    .await?;
    let sjsp = unit(&trf3, None, "other", "Seção Judiciária do Estado de São Paulo", "jfsp").await?;
    let sp_subsecao = unit(
        &trf3,
        Some(sjsp.id),
        "subsecao",
        "1ª Subseção Judiciária — São Paulo",
        "jfsp-01",
    )
    .await?;
    // Additional first-instance subseções under JFSP to demonstrate multi-subseção hierarchy (#102).
    unit(
        &trf3,
        Some(sjsp.id),
        "subsecao",
        "2ª Subseção Judiciária — Santos",
        "jfsp-02",
    )
    .await?;
    unit(
        &trf3,
        Some(sjsp.id),
        "subsecao",
        "5ª Subseção Judiciária — Campinas",
        "jfsp-05",
    )
    .await?;
    let units = Trf3Units {
        sede,
        torre_sul,
        ms,
        sjsp,
        sp_subsecao,
    };

    let trt2_sao_paulo = unit(&trt2, None, "other", "Município de São Paulo (sede)", "trt2-sao-paulo").await?;
    // Fórum-level child units under TRT2 São Paulo (#81 I9) so single-building closures stay isolated.
    unit(
        &trt2,
        Some(trt2_sao_paulo.id),
        "forum",
        "Fórum Trabalhista Ruy Barbosa",
        "trt2-forum-rui-barbosa",
    )
    .await?;
    unit(
        &trt2,
        Some(trt2_sao_paulo.id),
        "forum",
        "Fórum Trabalhista da Zona Sul",
        "trt2-forum-zona-sul",
    )
    .await?;
    unit(
        &trt2,
        Some(trt2_sao_paulo.id),
        "forum",
        "Fórum Trabalhista da Zona Leste",
        "trt2-forum-zona-leste",
    )
    .await?;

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
    for seed in trf3_entries(&trf3, &units) {
        entry(seed).await?;
    }
    entry(national_suggestions()).await?;

    Ok((tjsp, trt2))
}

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

    seeds.push(Seed {
        key: "tjsp-2026-sp-aniversario".to_string(),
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
        seeds.push(
            tribunal(trt2, key, Active, kind, from, to, title, &basis, TRT2_CALENDAR)
                .with_revision_reason(CONFIRMED_97),
        );
    }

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

fn trf3_entries(trf3: &Court, units: &Trf3Units) -> Vec<Seed> {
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

    for (key, on) in [("trf3-2026-04-20", "2026-04-20"), ("trf3-2026-06-05", "2026-06-05")] {
        seeds.push(
            t26(key, NoCourtBusiness, on, "Sem expediente", &art(p26, "Art. 2º")).with_revision_reason(CONFIRMED_97),
        );
    }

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
    let sp_subsecao = &units.sp_subsecao;
    let catrf3r_58 = "Portaria CATRF3R nº 48/2025, Art. 1º, alterado pela Portaria CATRF3R nº 58/2026";
    let catrf3r_59 = "Portaria CATRF3R nº 59/2026, Art. 1º";
    seeds.extend([
        unit_entry(
            trf3,
            sede,
            "trf3-2027-sede-sp-aniversario",
            Active,
            Holiday,
            "2027-01-25",
            "Aniversário da cidade de São Paulo",
            &format!("{catrf3r_59} (somente na sede em São Paulo); {SP_MUNICIPAL}"),
            TRF3_2027_URL,
        ),
        unit_entry(
            trf3,
            sede,
            "trf3-2026-sede-09-07",
            Active,
            Holiday,
            "2026-07-09",
            "Revolução Constitucionalista",
            &format!("{catrf3r_58} (somente na sede em São Paulo)"),
            TRF3_CATRF3R_58_URL,
        ),
        unit_entry(
            trf3,
            sede,
            "trf3-2027-sede-09-07",
            Active,
            Holiday,
            "2027-07-09",
            "Revolução Constitucionalista",
            &format!("{catrf3r_59} (somente na sede em São Paulo)"),
            TRF3_2027_URL,
        ),
        unit_entry(
            trf3,
            ms,
            "trf3-2026-ms-campo-grande",
            Active,
            Holiday,
            "2026-08-26",
            "Aniversário da cidade de Campo Grande",
            &format!("{catrf3r_58} (somente para a Turma Regional de MS)"),
            TRF3_CATRF3R_58_URL,
        ),
        unit_entry(
            trf3,
            ms,
            "trf3-2027-ms-campo-grande",
            Active,
            Holiday,
            "2027-08-26",
            "Aniversário da cidade de Campo Grande",
            &format!("{catrf3r_59} (somente para a Turma Regional de MS)"),
            TRF3_2027_URL,
        ),
        unit_entry(
            trf3,
            sjsp,
            "trf3-2026-sjsp-09-07",
            Active,
            Holiday,
            "2026-07-09",
            "Revolução Constitucionalista",
            "Portaria CJF3R nº 764/2025, Art. 1º (somente no Estado de São Paulo)",
            CJF3R_764_URL,
        ),
        unit_entry(
            trf3,
            sjsp,
            "trf3-2027-sjsp-09-07",
            Active,
            Holiday,
            "2027-07-09",
            "Revolução Constitucionalista",
            "Portaria CJF3R nº 867/2026, Art. 1º (somente no Estado de São Paulo)",
            CJF3R_867_URL,
        ),
        // DFORSP 338/2026 confirmed São Paulo's 25/01/2026 municipal holiday for the 1st Subseção (#102).
        unit_entry(
            trf3,
            sp_subsecao,
            "trf3-2026-jfsp-sp-aniversario",
            Active,
            Holiday,
            "2026-01-25",
            "Aniversário da cidade de São Paulo",
            &format!("Portaria DFORSP nº 338/2026; {SP_MUNICIPAL}"),
            DFORSP_URL,
        )
        .with_civil_holiday(),
        // 2027 Portaria DFORSP is published in January; stays Suggested until confirmed (#97, #102).
        unit_entry(
            trf3,
            sp_subsecao,
            "trf3-2027-jfsp-sp-aniversario",
            Suggested,
            Holiday,
            "2027-01-25",
            "Aniversário da cidade de São Paulo",
            &format!("{SP_MUNICIPAL}. Não confirmado: a Portaria DFORSP com os feriados municipais de 2027 ainda não foi publicada"),
            TRF3_CALENDAR,
        ),
    ]);

    // #81 I9 / #102: Portaria CATRF3R 53/2026 suspended deadlines strictly in Edifício Sede — Torre Sul.
    // Now scoped to the narrow fórum child unit `trf3-sede-torre-sul` as Active (never court-wide!).
    seeds.push(
        unit_entry(
            trf3,
            &units.torre_sul,
            "trf3-2026-03-02",
            Active,
            DeadlineSuspension,
            "2026-03-02",
            "Suspensão dos prazos e do expediente presencial — Edifício Sede, Torre Sul",
            "Portaria CATRF3R nº 53, de 20/02/2026, Arts. 1º e 2º (somente no Edifício Sede — Torre Sul)",
            TRF3_CATRF3R_53_URL,
        )
        .with_revision_reason(FORUM_SCOPED_102),
    );

    seeds
}

fn national_suggestions() -> Seed {
    Seed {
        key: "cnj-portaria-551-2026".to_string(),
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
