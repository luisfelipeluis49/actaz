//! Municipal civil holidays outside São Paulo capital (#102):
//! - 20 major Grande SP and Baixada Santista municipalities under TRT2 (Portaria GP nº 50/2025 for 2026 and
//!   Portaria GP nº 19/2026 for 2027, plus municipal laws), all marked `civil_holiday: true`.
//! - 12 major interior and metropolitan comarcas under TJSP, all marked `civil_holiday: true` (without duplicating
//!   statewide Provimento CSM closures).

use crate::models::calendar_entry::CalendarEntryStatus;
use crate::models::court::{Court, CourtUnit};
use crate::support::deadlines::CalendarEntryType;

use super::sp_core::{TJSP_FEED, TRT2_GP_2026, TRT2_GP_2026_URL, TRT2_GP_2027, TRT2_GP_2027_URL};
use super::{entry, unit, unit_entry};

struct FixedHoliday {
    slug: &'static str,
    mm_dd: &'static str,
    title: &'static str,
    law: &'static str,
}

struct MunicipalitySpec {
    code: &'static str,
    slug: &'static str,
    name: &'static str,
    holidays: &'static [FixedHoliday],
    corpus_christi_law: Option<&'static str>,
}

const TRT2_MUNICIPALITIES: &[MunicipalitySpec] = &[
    MunicipalitySpec {
        code: "trt2-guarulhos",
        slug: "guarulhos",
        name: "Município de Guarulhos",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "12-08",
            title: "Aniversário de Guarulhos e Nossa Senhora da Conceição",
            law: "Lei Municipal de Guarulhos nº 1.430/1967",
        }],
        corpus_christi_law: Some("Lei Municipal de Guarulhos nº 1.430/1967"),
    },
    MunicipalitySpec {
        code: "trt2-santos",
        slug: "santos",
        name: "Município de Santos",
        holidays: &[
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "01-26",
                title: "Aniversário de Santos",
                law: "Lei Municipal de Santos nº 3.249/1966",
            },
            FixedHoliday {
                slug: "monte-serrat",
                mm_dd: "09-08",
                title: "Nossa Senhora do Monte Serrat (Padroeira de Santos)",
                law: "Lei Municipal de Santos nº 3.249/1966",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Santos nº 3.249/1966"),
    },
    MunicipalitySpec {
        code: "trt2-osasco",
        slug: "osasco",
        name: "Município de Osasco",
        holidays: &[
            FixedHoliday {
                slug: "emancipacao",
                mm_dd: "02-19",
                title: "Emancipação Político-Administrativa de Osasco",
                law: "Lei Municipal de Osasco nº 2.863/1994",
            },
            FixedHoliday {
                slug: "santo-antonio",
                mm_dd: "06-13",
                title: "Dia de Santo Antônio (Padroeiro de Osasco)",
                law: "Lei Municipal de Osasco nº 2.863/1994",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Osasco nº 2.863/1994"),
    },
    MunicipalitySpec {
        code: "trt2-barueri",
        slug: "barueri",
        name: "Município de Barueri",
        holidays: &[
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "03-26",
                title: "Aniversário de Barueri",
                law: "Lei Municipal de Barueri nº 1.334/2002",
            },
            FixedHoliday {
                slug: "sao-joao",
                mm_dd: "06-24",
                title: "Dia de São João Batista (Padroeiro de Barueri)",
                law: "Lei Municipal de Barueri nº 1.334/2002",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Barueri nº 1.334/2002"),
    },
    MunicipalitySpec {
        code: "trt2-santo-andre",
        slug: "santo-andre",
        name: "Município de Santo André",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "04-08",
            title: "Aniversário de Santo André",
            law: "Lei Municipal de Santo André nº 8.151/2001",
        }],
        corpus_christi_law: Some("Lei Municipal de Santo André nº 8.151/2001"),
    },
    MunicipalitySpec {
        code: "trt2-sao-bernardo",
        slug: "sao-bernardo",
        name: "Município de São Bernardo do Campo",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "08-20",
            title: "Aniversário de São Bernardo do Campo",
            law: "Lei Municipal de São Bernardo do Campo nº 1.564/1967",
        }],
        corpus_christi_law: Some("Lei Municipal de São Bernardo do Campo nº 1.564/1967"),
    },
    MunicipalitySpec {
        code: "trt2-sao-caetano",
        slug: "sao-caetano",
        name: "Município de São Caetano do Sul",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "07-28",
            title: "Aniversário de São Caetano do Sul",
            law: "Lei Municipal de São Caetano do Sul nº 2.025/1972",
        }],
        corpus_christi_law: Some("Lei Municipal de São Caetano do Sul nº 2.025/1972"),
    },
    MunicipalitySpec {
        code: "trt2-diadema",
        slug: "diadema",
        name: "Município de Diadema",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "12-08",
            title: "Aniversário de Diadema e Imaculada Conceição",
            law: "Lei Municipal de Diadema nº 1.391/1995",
        }],
        corpus_christi_law: Some("Lei Municipal de Diadema nº 1.391/1995"),
    },
    MunicipalitySpec {
        code: "trt2-maua",
        slug: "maua",
        name: "Município de Mauá",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "12-08",
            title: "Aniversário de Mauá e Imaculada Conceição",
            law: "Lei Municipal de Mauá nº 1.076/1967",
        }],
        corpus_christi_law: Some("Lei Municipal de Mauá nº 1.076/1967"),
    },
    MunicipalitySpec {
        code: "trt2-mogi-das-cruzes",
        slug: "mogi-das-cruzes",
        name: "Município de Mogi das Cruzes",
        holidays: &[
            FixedHoliday {
                slug: "santana",
                mm_dd: "07-26",
                title: "Dia de Sant'Ana (Padroeira de Mogi das Cruzes)",
                law: "Lei Municipal de Mogi das Cruzes nº 1.720/1967",
            },
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "09-01",
                title: "Aniversário de Mogi das Cruzes",
                law: "Lei Municipal de Mogi das Cruzes nº 1.720/1967",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Mogi das Cruzes nº 1.720/1967"),
    },
    MunicipalitySpec {
        code: "trt2-suzano",
        slug: "suzano",
        name: "Município de Suzano",
        holidays: &[
            FixedHoliday {
                slug: "sao-sebastiao",
                mm_dd: "01-20",
                title: "Dia de São Sebastião (Padroeiro de Suzano)",
                law: "Lei Municipal de Suzano nº 1.016/1967",
            },
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "04-02",
                title: "Aniversário de Suzano",
                law: "Lei Municipal de Suzano nº 1.016/1967",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Suzano nº 1.016/1967"),
    },
    MunicipalitySpec {
        code: "trt2-carapicuiba",
        slug: "carapicuiba",
        name: "Município de Carapicuíba",
        holidays: &[
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "03-26",
                title: "Aniversário de Carapicuíba",
                law: "Lei Municipal de Carapicuíba nº 1.719/1995",
            },
            FixedHoliday {
                slug: "sao-pedro",
                mm_dd: "06-29",
                title: "Dia de São Pedro (Padroeiro de Carapicuíba)",
                law: "Lei Municipal de Carapicuíba nº 1.719/1995",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Carapicuíba nº 1.719/1995"),
    },
    MunicipalitySpec {
        code: "trt2-cotia",
        slug: "cotia",
        name: "Município de Cotia",
        holidays: &[
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "04-02",
                title: "Aniversário de Cotia",
                law: "Lei Municipal de Cotia nº 895/1997",
            },
            FixedHoliday {
                slug: "monte-serrat",
                mm_dd: "12-08",
                title: "Nossa Senhora do Monte Serrat (Padroeira de Cotia)",
                law: "Lei Municipal de Cotia nº 895/1997",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Cotia nº 895/1997"),
    },
    MunicipalitySpec {
        code: "trt2-taboao-da-serra",
        slug: "taboao-da-serra",
        name: "Município de Taboão da Serra",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "02-19",
            title: "Aniversário de Taboão da Serra",
            law: "Lei Municipal de Taboão da Serra nº 1.084/1995",
        }],
        corpus_christi_law: Some("Lei Municipal de Taboão da Serra nº 1.084/1995"),
    },
    MunicipalitySpec {
        code: "trt2-praia-grande",
        slug: "praia-grande",
        name: "Município de Praia Grande",
        holidays: &[
            FixedHoliday {
                slug: "emancipacao",
                mm_dd: "01-19",
                title: "Emancipação de Praia Grande",
                law: "Lei Municipal de Praia Grande nº 951/1996",
            },
            FixedHoliday {
                slug: "sao-pedro",
                mm_dd: "06-29",
                title: "Dia de São Pedro (Padroeiro de Praia Grande)",
                law: "Lei Municipal de Praia Grande nº 951/1996",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Praia Grande nº 951/1996"),
    },
    MunicipalitySpec {
        code: "trt2-sao-vicente",
        slug: "sao-vicente",
        name: "Município de São Vicente",
        holidays: &[FixedHoliday {
            slug: "fundacao",
            mm_dd: "01-22",
            title: "Fundação de São Vicente",
            law: "Lei Municipal de São Vicente nº 1.245/1967",
        }],
        corpus_christi_law: Some("Lei Municipal de São Vicente nº 1.245/1967"),
    },
    MunicipalitySpec {
        code: "trt2-cubatao",
        slug: "cubatao",
        name: "Município de Cubatão",
        holidays: &[
            FixedHoliday {
                slug: "emancipacao",
                mm_dd: "04-09",
                title: "Emancipação de Cubatão",
                law: "Lei Municipal de Cubatão nº 665/1967",
            },
            FixedHoliday {
                slug: "nossa-senhora-lapa",
                mm_dd: "08-15",
                title: "Nossa Senhora da Lapa (Padroeira de Cubatão)",
                law: "Lei Municipal de Cubatão nº 665/1967",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Cubatão nº 665/1967"),
    },
    MunicipalitySpec {
        code: "trt2-guaruja",
        slug: "guaruja",
        name: "Município de Guarujá",
        holidays: &[
            FixedHoliday {
                slug: "santo-amaro",
                mm_dd: "01-15",
                title: "Dia de Santo Amaro (Padroeiro de Guarujá)",
                law: "Lei Municipal de Guarujá nº 924/1967",
            },
            FixedHoliday {
                slug: "emancipacao",
                mm_dd: "06-30",
                title: "Emancipação de Guarujá",
                law: "Lei Municipal de Guarujá nº 924/1967",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Guarujá nº 924/1967"),
    },
    MunicipalitySpec {
        code: "trt2-santana-de-parnaiba",
        slug: "santana-de-parnaiba",
        name: "Município de Santana de Parnaíba",
        holidays: &[
            FixedHoliday {
                slug: "santana",
                mm_dd: "07-26",
                title: "Dia de Sant'Ana (Padroeira de Santana de Parnaíba)",
                law: "Lei Municipal de Santana de Parnaíba nº 1.930/1995",
            },
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "11-14",
                title: "Aniversário de Santana de Parnaíba",
                law: "Lei Municipal de Santana de Parnaíba nº 1.930/1995",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Santana de Parnaíba nº 1.930/1995"),
    },
    MunicipalitySpec {
        code: "trt2-poa",
        slug: "poa",
        name: "Município de Poá",
        holidays: &[
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "03-26",
                title: "Aniversário de Poá",
                law: "Lei Municipal de Poá nº 951/1967",
            },
            FixedHoliday {
                slug: "sao-joao",
                mm_dd: "06-24",
                title: "Dia de São João Batista (Padroeiro de Poá)",
                law: "Lei Municipal de Poá nº 951/1967",
            },
        ],
        corpus_christi_law: Some("Lei Municipal de Poá nº 951/1967"),
    },
];

const TJSP_COMARCAS: &[MunicipalitySpec] = &[
    MunicipalitySpec {
        code: "tjsp-guarulhos",
        slug: "guarulhos",
        name: "Comarca de Guarulhos",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "12-08",
            title: "Aniversário de Guarulhos e Nossa Senhora da Conceição",
            law: "Lei Municipal de Guarulhos nº 1.430/1967",
        }],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-santos",
        slug: "santos",
        name: "Comarca de Santos",
        holidays: &[
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "01-26",
                title: "Aniversário de Santos",
                law: "Lei Municipal de Santos nº 3.249/1966",
            },
            FixedHoliday {
                slug: "monte-serrat",
                mm_dd: "09-08",
                title: "Nossa Senhora do Monte Serrat (Padroeira de Santos)",
                law: "Lei Municipal de Santos nº 3.249/1966",
            },
        ],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-osasco",
        slug: "osasco",
        name: "Comarca de Osasco",
        holidays: &[
            FixedHoliday {
                slug: "emancipacao",
                mm_dd: "02-19",
                title: "Emancipação Político-Administrativa de Osasco",
                law: "Lei Municipal de Osasco nº 2.863/1994",
            },
            FixedHoliday {
                slug: "santo-antonio",
                mm_dd: "06-13",
                title: "Dia de Santo Antônio (Padroeiro de Osasco)",
                law: "Lei Municipal de Osasco nº 2.863/1994",
            },
        ],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-barueri",
        slug: "barueri",
        name: "Comarca de Barueri",
        holidays: &[
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "03-26",
                title: "Aniversário de Barueri",
                law: "Lei Municipal de Barueri nº 1.334/2002",
            },
            FixedHoliday {
                slug: "sao-joao",
                mm_dd: "06-24",
                title: "Dia de São João Batista (Padroeiro de Barueri)",
                law: "Lei Municipal de Barueri nº 1.334/2002",
            },
        ],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-santo-andre",
        slug: "santo-andre",
        name: "Comarca de Santo André",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "04-08",
            title: "Aniversário de Santo André",
            law: "Lei Municipal de Santo André nº 8.151/2001",
        }],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-sao-bernardo",
        slug: "sao-bernardo",
        name: "Comarca de São Bernardo do Campo",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "08-20",
            title: "Aniversário de São Bernardo do Campo",
            law: "Lei Municipal de São Bernardo do Campo nº 1.564/1967",
        }],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-campinas",
        slug: "campinas",
        name: "Comarca de Campinas",
        holidays: &[FixedHoliday {
            slug: "imaculada-conceicao",
            mm_dd: "12-08",
            title: "Dia de Nossa Senhora da Conceição (Padroeira de Campinas)",
            law: "Lei Municipal de Campinas nº 11.128/2001",
        }],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-ribeirao-preto",
        slug: "ribeirao-preto",
        name: "Comarca de Ribeirão Preto",
        holidays: &[
            FixedHoliday {
                slug: "sao-sebastiao",
                mm_dd: "01-20",
                title: "Dia de São Sebastião (Padroeiro de Ribeirão Preto)",
                law: "Lei Municipal de Ribeirão Preto nº 1.874/1967",
            },
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "06-19",
                title: "Aniversário de Ribeirão Preto",
                law: "Lei Municipal de Ribeirão Preto nº 1.874/1967",
            },
        ],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-sorocaba",
        slug: "sorocaba",
        name: "Comarca de Sorocaba",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "08-15",
            title: "Aniversário de Sorocaba e Nossa Senhora da Ponte",
            law: "Lei Municipal de Sorocaba nº 1.441/1967",
        }],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-sao-jose-dos-campos",
        slug: "sao-jose-dos-campos",
        name: "Comarca de São José dos Campos",
        holidays: &[
            FixedHoliday {
                slug: "sao-jose",
                mm_dd: "03-19",
                title: "Dia de São José (Padroeiro de São José dos Campos)",
                law: "Lei Municipal de São José dos Campos nº 1.384/1967",
            },
            FixedHoliday {
                slug: "aniversario",
                mm_dd: "07-27",
                title: "Aniversário de São José dos Campos",
                law: "Lei Municipal de São José dos Campos nº 1.384/1967",
            },
        ],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-jundiai",
        slug: "jundiai",
        name: "Comarca de Jundiaí",
        holidays: &[FixedHoliday {
            slug: "nossa-senhora-desterro",
            mm_dd: "08-15",
            title: "Dia de Nossa Senhora do Desterro (Padroeira de Jundiaí)",
            law: "Lei Municipal de Jundiaí nº 1.464/1967",
        }],
        corpus_christi_law: None,
    },
    MunicipalitySpec {
        code: "tjsp-bauru",
        slug: "bauru",
        name: "Comarca de Bauru",
        holidays: &[FixedHoliday {
            slug: "aniversario",
            mm_dd: "08-01",
            title: "Aniversário de Bauru",
            law: "Lei Municipal de Bauru nº 1.296/1967",
        }],
        corpus_christi_law: None,
    },
];

pub(super) async fn seed(tjsp: &Court, trt2: &Court) -> laravel::Result<()> {
    for spec in TRT2_MUNICIPALITIES {
        let m_unit = unit(trt2, None, "other", spec.name, spec.code).await?;
        seed_trt2_municipality(trt2, &m_unit, spec).await?;
    }

    for spec in TJSP_COMARCAS {
        let comarca = CourtUnit::find_or_create_comarca(tjsp, spec.name, spec.code).await?;
        seed_tjsp_comarca(tjsp, &comarca, spec).await?;
    }

    Ok(())
}

async fn seed_trt2_municipality(trt2: &Court, m_unit: &CourtUnit, spec: &MunicipalitySpec) -> laravel::Result<()> {
    let years = [
        (2026, "2026-06-04", TRT2_GP_2026, TRT2_GP_2026_URL),
        (2027, "2027-05-27", TRT2_GP_2027, TRT2_GP_2027_URL),
    ];

    for (year, corpus_christi, gp, url) in years {
        for h in spec.holidays {
            let on = format!("{year}-{}", h.mm_dd);
            entry(
                unit_entry(
                    trt2,
                    m_unit,
                    format!("trt2-{year}-{}-{}", spec.slug, h.slug),
                    CalendarEntryStatus::Active,
                    CalendarEntryType::Holiday,
                    &on,
                    h.title,
                    &format!("{gp}; {}", h.law),
                    url,
                )
                .with_civil_holiday(),
            )
            .await?;
        }
        if let Some(law) = spec.corpus_christi_law {
            entry(
                unit_entry(
                    trt2,
                    m_unit,
                    format!("trt2-{year}-{}-corpus-christi", spec.slug),
                    CalendarEntryStatus::Active,
                    CalendarEntryType::Holiday,
                    corpus_christi,
                    &format!("Corpus Christi ({})", spec.name),
                    &format!("{gp}; {law}"),
                    url,
                )
                .with_civil_holiday(),
            )
            .await?;
        }
    }

    Ok(())
}

async fn seed_tjsp_comarca(tjsp: &Court, comarca: &CourtUnit, spec: &MunicipalitySpec) -> laravel::Result<()> {
    for year in [2026, 2027] {
        for h in spec.holidays {
            let on = format!("{year}-{}", h.mm_dd);
            entry(
                unit_entry(
                    tjsp,
                    comarca,
                    format!("tjsp-{year}-{}-{}", spec.slug, h.slug),
                    CalendarEntryStatus::Active,
                    CalendarEntryType::Holiday,
                    &on,
                    h.title,
                    &format!("Feriado municipal ({})", h.law),
                    TJSP_FEED,
                )
                .with_civil_holiday(),
            )
            .await?;
        }
    }

    Ok(())
}
