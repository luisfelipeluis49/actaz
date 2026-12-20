//! Municipal holidays outside São Paulo capital (#102):
//! - 20 major Grande SP and Baixada Santista municipalities under TRT2 (Portaria GP nº 50/2025 for 2026 and
//!   Portaria GP nº 19/2026 for 2027). Only holidays backed by a verified municipal law are marked
//!   `civil_holiday: true`; unverified court holidays keep `civil_holiday: false` (conservative earlier extrajudicial
//!   date) and cite the TRT2 Portaria with `TODO(legal)`.
//! - 12 major interior and metropolitan comarcas under TJSP (without duplicating statewide Provimento CSM closures),
//!   following the same conservative `civil_holiday` rule.

use crate::models::calendar_entry::CalendarEntryStatus;
use crate::models::court::{Court, CourtUnit};
use crate::support::deadlines::CalendarEntryType;

use super::sp_core::{TJSP_FEED, TRT2_GP_2026, TRT2_GP_2026_URL, TRT2_GP_2027, TRT2_GP_2027_URL};
use super::{entry, unit, unit_entry};

struct FixedHoliday {
    slug: &'static str,
    mm_dd: &'static str,
    title: &'static str,
    /// Verified municipal statute or official act; `None` emits a `TODO(legal)` citation.
    law: Option<&'static str>,
    status: CalendarEntryStatus,
    civil_holiday: bool,
}

struct CorpusChristiSpec {
    law: Option<&'static str>,
    civil_holiday: bool,
}

struct MunicipalitySpec {
    code: &'static str,
    slug: &'static str,
    name: &'static str,
    city: &'static str,
    holidays: &'static [FixedHoliday],
    corpus_christi: Option<CorpusChristiSpec>,
}

const fn verified(slug: &'static str, mm_dd: &'static str, title: &'static str, law: &'static str) -> FixedHoliday {
    FixedHoliday {
        slug,
        mm_dd,
        title,
        law: Some(law),
        status: CalendarEntryStatus::Active,
        civil_holiday: true,
    }
}

const fn unverified(slug: &'static str, mm_dd: &'static str, title: &'static str) -> FixedHoliday {
    FixedHoliday {
        slug,
        mm_dd,
        title,
        law: None,
        status: CalendarEntryStatus::Active,
        civil_holiday: false,
    }
}

const fn suggested(slug: &'static str, mm_dd: &'static str, title: &'static str) -> FixedHoliday {
    FixedHoliday {
        slug,
        mm_dd,
        title,
        law: None,
        status: CalendarEntryStatus::Suggested,
        civil_holiday: false,
    }
}

const CC_UNVERIFIED: Option<CorpusChristiSpec> = Some(CorpusChristiSpec {
    law: None,
    civil_holiday: false,
});

const fn cc_verified(law: &'static str) -> Option<CorpusChristiSpec> {
    Some(CorpusChristiSpec {
        law: Some(law),
        civil_holiday: true,
    })
}

const TRT2_PORTARIAS_NOTE: &str = "Portaria GP TRT2 nº 50/2025 e nº 19/2026";

const TRT2_MUNICIPALITIES: &[MunicipalitySpec] = &[
    MunicipalitySpec {
        code: "trt2-guarulhos",
        slug: "guarulhos",
        name: "Município de Guarulhos",
        city: "Guarulhos",
        holidays: &[verified(
            "aniversario",
            "12-08",
            "Aniversário de Guarulhos e Nossa Senhora da Conceição",
            TRT2_PORTARIAS_NOTE,
        )],
        corpus_christi: cc_verified("Lei Municipal de Guarulhos nº 7.470/2016"),
    },
    MunicipalitySpec {
        code: "trt2-santos",
        slug: "santos",
        name: "Município de Santos",
        city: "Santos",
        holidays: &[
            verified(
                "aniversario",
                "01-26",
                "Aniversário de Santos",
                "Lei Orgânica do Município de Santos",
            ),
            verified(
                "monte-serrat",
                "09-08",
                "Nossa Senhora do Monte Serrat (Padroeira de Santos)",
                TRT2_PORTARIAS_NOTE,
            ),
        ],
        corpus_christi: cc_verified(TRT2_PORTARIAS_NOTE),
    },
    MunicipalitySpec {
        code: "trt2-osasco",
        slug: "osasco",
        name: "Município de Osasco",
        city: "Osasco",
        holidays: &[
            verified(
                "emancipacao",
                "02-19",
                "Emancipação Político-Administrativa de Osasco",
                "Lei Municipal de Osasco nº 3.830/2004",
            ),
            unverified("santo-antonio", "06-13", "Dia de Santo Antônio (Padroeiro de Osasco)"),
        ],
        corpus_christi: cc_verified("Lei Municipal de Osasco nº 984/1970"),
    },
    MunicipalitySpec {
        code: "trt2-barueri",
        slug: "barueri",
        name: "Município de Barueri",
        city: "Barueri",
        holidays: &[
            unverified("aniversario", "03-26", "Aniversário de Barueri"),
            verified(
                "sao-joao",
                "06-24",
                "Dia de São João Batista (Padroeiro de Barueri)",
                "Lei Municipal de Barueri nº 21/1967",
            ),
        ],
        corpus_christi: cc_verified(TRT2_PORTARIAS_NOTE),
    },
    MunicipalitySpec {
        code: "trt2-santo-andre",
        slug: "santo-andre",
        name: "Município de Santo André",
        city: "Santo André",
        holidays: &[verified(
            "aniversario",
            "04-08",
            "Aniversário de Santo André",
            "Lei Municipal de Santo André nº 2.634/1967",
        )],
        corpus_christi: cc_verified("Lei Municipal de Santo André nº 2.634/1967"),
    },
    MunicipalitySpec {
        code: "trt2-sao-bernardo",
        slug: "sao-bernardo",
        name: "Município de São Bernardo do Campo",
        city: "São Bernardo do Campo",
        holidays: &[verified(
            "aniversario",
            "08-20",
            "Aniversário de São Bernardo do Campo",
            "Lei Municipal de São Bernardo do Campo nº 1.493/1967",
        )],
        corpus_christi: cc_verified("Lei Municipal de São Bernardo do Campo nº 1.493/1967"),
    },
    MunicipalitySpec {
        code: "trt2-sao-caetano",
        slug: "sao-caetano",
        name: "Município de São Caetano do Sul",
        city: "São Caetano do Sul",
        holidays: &[unverified("aniversario", "07-28", "Aniversário de São Caetano do Sul")],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-diadema",
        slug: "diadema",
        name: "Município de Diadema",
        city: "Diadema",
        holidays: &[verified(
            "aniversario",
            "12-08",
            "Aniversário de Diadema e Imaculada Conceição",
            "Lei Municipal de Diadema nº 280/1967",
        )],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-maua",
        slug: "maua",
        name: "Município de Mauá",
        city: "Mauá",
        holidays: &[verified(
            "aniversario",
            "12-08",
            "Aniversário de Mauá e Imaculada Conceição",
            "Lei Municipal de Mauá nº 1.235/1972",
        )],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-mogi-das-cruzes",
        slug: "mogi-das-cruzes",
        name: "Município de Mogi das Cruzes",
        city: "Mogi das Cruzes",
        holidays: &[
            unverified("santana", "07-26", "Dia de Sant'Ana (Padroeira de Mogi das Cruzes)"),
            unverified("aniversario", "09-01", "Aniversário de Mogi das Cruzes"),
        ],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-suzano",
        slug: "suzano",
        name: "Município de Suzano",
        city: "Suzano",
        holidays: &[
            unverified("sao-sebastiao", "01-20", "Dia de São Sebastião (Padroeiro de Suzano)"),
            unverified("aniversario", "04-02", "Aniversário de Suzano"),
        ],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-carapicuiba",
        slug: "carapicuiba",
        name: "Município de Carapicuíba",
        city: "Carapicuíba",
        holidays: &[
            unverified("aniversario", "03-26", "Aniversário de Carapicuíba"),
            unverified("sao-pedro", "06-29", "Dia de São Pedro (Padroeiro de Carapicuíba)"),
        ],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-cotia",
        slug: "cotia",
        name: "Município de Cotia",
        city: "Cotia",
        holidays: &[
            unverified("aniversario", "04-02", "Aniversário de Cotia"),
            verified(
                "monte-serrat",
                "09-08",
                "Nossa Senhora do Monte Serrat (Padroeira de Cotia)",
                "Lei Municipal de Cotia nº 1.484/2009",
            ),
        ],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-taboao-da-serra",
        slug: "taboao-da-serra",
        name: "Município de Taboão da Serra",
        city: "Taboão da Serra",
        holidays: &[unverified("aniversario", "02-19", "Aniversário de Taboão da Serra")],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-praia-grande",
        slug: "praia-grande",
        name: "Município de Praia Grande",
        city: "Praia Grande",
        holidays: &[
            unverified("emancipacao", "01-19", "Emancipação de Praia Grande"),
            unverified("sao-pedro", "06-29", "Dia de São Pedro (Padroeiro de Praia Grande)"),
        ],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-sao-vicente",
        slug: "sao-vicente",
        name: "Município de São Vicente",
        city: "São Vicente",
        holidays: &[unverified("fundacao", "01-22", "Fundação de São Vicente")],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-cubatao",
        slug: "cubatao",
        name: "Município de Cubatão",
        city: "Cubatão",
        holidays: &[
            unverified("emancipacao", "04-09", "Emancipação de Cubatão"),
            unverified(
                "nossa-senhora-lapa",
                "08-15",
                "Nossa Senhora da Lapa (Padroeira de Cubatão)",
            ),
        ],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-guaruja",
        slug: "guaruja",
        name: "Município de Guarujá",
        city: "Guarujá",
        holidays: &[
            unverified("santo-amaro", "01-15", "Dia de Santo Amaro (Padroeiro de Guarujá)"),
            suggested("emancipacao", "06-30", "Emancipação de Guarujá"),
        ],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-santana-de-parnaiba",
        slug: "santana-de-parnaiba",
        name: "Município de Santana de Parnaíba",
        city: "Santana de Parnaíba",
        holidays: &[
            unverified("santana", "07-26", "Dia de Sant'Ana (Padroeira de Santana de Parnaíba)"),
            unverified("aniversario", "11-14", "Aniversário de Santana de Parnaíba"),
        ],
        corpus_christi: CC_UNVERIFIED,
    },
    MunicipalitySpec {
        code: "trt2-poa",
        slug: "poa",
        name: "Município de Poá",
        city: "Poá",
        holidays: &[
            unverified("aniversario", "03-26", "Aniversário de Poá"),
            suggested("sao-joao", "06-24", "Dia de São João Batista (Padroeiro de Poá)"),
        ],
        corpus_christi: CC_UNVERIFIED,
    },
];

const TJSP_COMARCAS: &[MunicipalitySpec] = &[
    MunicipalitySpec {
        code: "tjsp-guarulhos",
        slug: "guarulhos",
        name: "Comarca de Guarulhos",
        city: "Guarulhos",
        holidays: &[verified(
            "aniversario",
            "12-08",
            "Aniversário de Guarulhos e Nossa Senhora da Conceição",
            TRT2_PORTARIAS_NOTE,
        )],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-santos",
        slug: "santos",
        name: "Comarca de Santos",
        city: "Santos",
        holidays: &[
            verified(
                "aniversario",
                "01-26",
                "Aniversário de Santos",
                "Lei Orgânica do Município de Santos",
            ),
            verified(
                "monte-serrat",
                "09-08",
                "Nossa Senhora do Monte Serrat (Padroeira de Santos)",
                TRT2_PORTARIAS_NOTE,
            ),
        ],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-osasco",
        slug: "osasco",
        name: "Comarca de Osasco",
        city: "Osasco",
        holidays: &[
            verified(
                "emancipacao",
                "02-19",
                "Emancipação Político-Administrativa de Osasco",
                "Lei Municipal de Osasco nº 3.830/2004",
            ),
            unverified("santo-antonio", "06-13", "Dia de Santo Antônio (Padroeiro de Osasco)"),
        ],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-barueri",
        slug: "barueri",
        name: "Comarca de Barueri",
        city: "Barueri",
        holidays: &[
            unverified("aniversario", "03-26", "Aniversário de Barueri"),
            verified(
                "sao-joao",
                "06-24",
                "Dia de São João Batista (Padroeiro de Barueri)",
                "Lei Municipal de Barueri nº 21/1967",
            ),
        ],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-santo-andre",
        slug: "santo-andre",
        name: "Comarca de Santo André",
        city: "Santo André",
        holidays: &[verified(
            "aniversario",
            "04-08",
            "Aniversário de Santo André",
            "Lei Municipal de Santo André nº 2.634/1967",
        )],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-sao-bernardo",
        slug: "sao-bernardo",
        name: "Comarca de São Bernardo do Campo",
        city: "São Bernardo do Campo",
        holidays: &[verified(
            "aniversario",
            "08-20",
            "Aniversário de São Bernardo do Campo",
            "Lei Municipal de São Bernardo do Campo nº 1.493/1967",
        )],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-campinas",
        slug: "campinas",
        name: "Comarca de Campinas",
        city: "Campinas",
        holidays: &[unverified(
            "imaculada-conceicao",
            "12-08",
            "Dia de Nossa Senhora da Conceição (Padroeira de Campinas)",
        )],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-ribeirao-preto",
        slug: "ribeirao-preto",
        name: "Comarca de Ribeirão Preto",
        city: "Ribeirão Preto",
        holidays: &[
            unverified(
                "sao-sebastiao",
                "01-20",
                "Dia de São Sebastião (Padroeiro de Ribeirão Preto)",
            ),
            unverified("aniversario", "06-19", "Aniversário de Ribeirão Preto"),
        ],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-sorocaba",
        slug: "sorocaba",
        name: "Comarca de Sorocaba",
        city: "Sorocaba",
        holidays: &[unverified(
            "aniversario",
            "08-15",
            "Aniversário de Sorocaba e Nossa Senhora da Ponte",
        )],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-sao-jose-dos-campos",
        slug: "sao-jose-dos-campos",
        name: "Comarca de São José dos Campos",
        city: "São José dos Campos",
        holidays: &[
            unverified(
                "sao-jose",
                "03-19",
                "Dia de São José (Padroeiro de São José dos Campos)",
            ),
            unverified("aniversario", "07-27", "Aniversário de São José dos Campos"),
        ],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-jundiai",
        slug: "jundiai",
        name: "Comarca de Jundiaí",
        city: "Jundiaí",
        holidays: &[unverified(
            "nossa-senhora-desterro",
            "08-15",
            "Dia de Nossa Senhora do Desterro (Padroeira de Jundiaí)",
        )],
        corpus_christi: None,
    },
    MunicipalitySpec {
        code: "tjsp-bauru",
        slug: "bauru",
        name: "Comarca de Bauru",
        city: "Bauru",
        holidays: &[unverified("aniversario", "08-01", "Aniversário de Bauru")],
        corpus_christi: None,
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

fn trt2_basis(gp: &str, law: Option<&str>, status: CalendarEntryStatus) -> String {
    match law {
        Some(l) if l == TRT2_PORTARIAS_NOTE => gp.to_string(),
        Some(l) => format!("{gp}; {l}"),
        None if status == CalendarEntryStatus::Suggested => {
            format!("{gp} (TODO(legal): confirmar se feriado municipal ou ponto facultativo)")
        }
        None => format!("{gp} (TODO(legal): confirmar lei municipal)"),
    }
}

fn tjsp_basis(city: &str, law: Option<&str>) -> String {
    match law {
        Some(l) => format!("Feriado municipal ({l})"),
        None => format!(
            "Calendário oficial TJSP / legislação municipal de {city} (TODO(legal): confirmar número da lei municipal)"
        ),
    }
}

async fn seed_trt2_municipality(trt2: &Court, m_unit: &CourtUnit, spec: &MunicipalitySpec) -> laravel::Result<()> {
    let years = [
        (2026, "2026-06-04", TRT2_GP_2026, TRT2_GP_2026_URL),
        (2027, "2027-05-27", TRT2_GP_2027, TRT2_GP_2027_URL),
    ];

    for (year, corpus_christi, gp, url) in years {
        for h in spec.holidays {
            let on = format!("{year}-{}", h.mm_dd);
            let basis = trt2_basis(gp, h.law, h.status);
            let mut seed = unit_entry(
                trt2,
                m_unit,
                format!("trt2-{year}-{}-{}", spec.slug, h.slug),
                h.status,
                CalendarEntryType::Holiday,
                &on,
                h.title,
                &basis,
                url,
            );
            if h.civil_holiday {
                seed = seed.with_civil_holiday();
            }
            entry(seed).await?;
        }
        if let Some(cc) = &spec.corpus_christi {
            let basis = trt2_basis(gp, cc.law, CalendarEntryStatus::Active);
            let mut seed = unit_entry(
                trt2,
                m_unit,
                format!("trt2-{year}-{}-corpus-christi", spec.slug),
                CalendarEntryStatus::Active,
                CalendarEntryType::Holiday,
                corpus_christi,
                &format!("Corpus Christi ({})", spec.name),
                &basis,
                url,
            );
            if cc.civil_holiday {
                seed = seed.with_civil_holiday();
            }
            entry(seed).await?;
        }
    }

    Ok(())
}

async fn seed_tjsp_comarca(tjsp: &Court, comarca: &CourtUnit, spec: &MunicipalitySpec) -> laravel::Result<()> {
    for year in [2026, 2027] {
        for h in spec.holidays {
            let on = format!("{year}-{}", h.mm_dd);
            let basis = tjsp_basis(spec.city, h.law);
            let mut seed = unit_entry(
                tjsp,
                comarca,
                format!("tjsp-{year}-{}-{}", spec.slug, h.slug),
                h.status,
                CalendarEntryType::Holiday,
                &on,
                h.title,
                &basis,
                TJSP_FEED,
            );
            if h.civil_holiday {
                seed = seed.with_civil_holiday();
            }
            entry(seed).await?;
        }
    }

    Ok(())
}
