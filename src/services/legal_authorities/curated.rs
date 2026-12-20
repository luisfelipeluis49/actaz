//! Curated offline fixture set of public STF and STJ authorities (#215, ADR 0080).
//!
//! All records point to official STF/STJ HTTPS portals and default to `validity_status = "nao_verificada"`
//! because no live portal check is performed during offline fixture loading.

use laravel::time::{Timestamp, civil::Date};

use super::AuthorityImportRecord;

struct CuratedSpec {
    court: &'static str,
    kind: &'static str,
    identifier: &'static str,
    title: &'static str,
    enunciado: &'static str,
    source_url: &'static str,
    edition: &'static str,
    published_on: (i16, i8, i8),
}

fn spec_to_record(spec: &CuratedSpec, retrieved_at: Timestamp) -> AuthorityImportRecord {
    let (y, m, d) = spec.published_on;
    AuthorityImportRecord {
        court: spec.court.to_string(),
        kind: spec.kind.to_string(),
        identifier: spec.identifier.to_string(),
        title: spec.title.to_string(),
        enunciado: spec.enunciado.to_string(),
        source_url: spec.source_url.to_string(),
        edition: spec.edition.to_string(),
        published_on: Date::constant(y, m, d),
        validity_status: "nao_verificada".to_string(),
        validity_checked_at: None,
        retrieved_at,
        text_sha256: None,
    }
}

/// Returns 14 curated public STF/STJ authorities covering all 5 authority kinds.
pub fn curated_authorities() -> Vec<AuthorityImportRecord> {
    let retrieved_at = Timestamp::from_second(1_766_188_800).expect("valid curated timestamp");
    CURATED_SPECS
        .iter()
        .map(|spec| spec_to_record(spec, retrieved_at))
        .collect()
}

const CURATED_SPECS: &[CuratedSpec] = &[
    CuratedSpec {
        court: "STF",
        kind: "sumula_vinculante",
        identifier: "Súmula Vinculante 13",
        title: "Vedação ao nepotismo na Administração Pública",
        enunciado: "A nomeação de cônjuge, companheiro ou parente em linha reta, colateral ou por afinidade, até o terceiro grau, inclusive, da autoridade nomeante ou de servidor da mesma pessoa jurídica investido em cargo de direção, chefia ou assessoramento, para o exercício de cargo em comissão ou de confiança ou, ainda, de função gratificada na administração pública direta e indireta em qualquer dos poderes da União, dos Estados, do Distrito Federal e dos Municípios, compreendido o ajuste mediante designações recíprocas, viola a Constituição Federal.",
        source_url: "https://portal.stf.jus.br/jurisprudencia/sumariosumulas.asp?base=26&sumula=1227",
        edition: "DJe 29/08/2008",
        published_on: (2008, 8, 29),
    },
    CuratedSpec {
        court: "STF",
        kind: "sumula_vinculante",
        identifier: "Súmula Vinculante 14",
        title: "Acesso amplo do defensor aos elementos de prova documentados em inquérito",
        enunciado: "É direito do defensor, no interesse do representado, ter acesso amplo aos elementos de prova que, já documentados em procedimento investigatório realizado por órgão com competência de polícia judiciária, digam respeito ao exercício do direito de defesa.",
        source_url: "https://portal.stf.jus.br/jurisprudencia/sumariosumulas.asp?base=26&sumula=1230",
        edition: "DJe 09/02/2009",
        published_on: (2009, 2, 9),
    },
    CuratedSpec {
        court: "STF",
        kind: "sumula_vinculante",
        identifier: "Súmula Vinculante 25",
        title: "Ilicitude da prisão civil de depositário infiel",
        enunciado: "É ilícita a prisão civil de depositário infiel, qualquer que seja a modalidade do depósito.",
        source_url: "https://portal.stf.jus.br/jurisprudencia/sumariosumulas.asp?base=26&sumula=1268",
        edition: "DJe 23/12/2009",
        published_on: (2009, 12, 23),
    },
    CuratedSpec {
        court: "STF",
        kind: "sumula",
        identifier: "Súmula 473",
        title: "Autotutela administrativa para anulação e revogação de atos",
        enunciado: "A administração pode anular seus próprios atos, quando eivados de vícios que os tornam ilegais, porque deles não se originam direitos; ou revogá-los, por motivo de conveniência ou oportunidade, respeitados os direitos adquiridos, e ressalvada, em todos os casos, a apreciação judicial.",
        source_url: "https://portal.stf.jus.br/jurisprudencia/sumariosumulas.asp?base=30&sumula=1970",
        edition: "DJ 10/12/1969",
        published_on: (1969, 12, 10),
    },
    CuratedSpec {
        court: "STF",
        kind: "repercussao_geral",
        identifier: "Tema 793",
        title: "Responsabilidade solidária dos entes federados pelo dever de prestar assistência à saúde",
        enunciado: "Os entes da federação, em decorrência da competência comum, são solidariamente responsáveis nas demandas prestacionais na área da saúde, e diante dos critérios constitucionais de descentralização e hierarquização, compete à autoridade judicial direcionar o cumprimento conforme as regras de repartição de competências e determinar o ressarcimento a quem suportou o ônus financeiro.",
        source_url: "https://portal.stf.jus.br/jurisprudenciaRepercussao/verAndamentoProcesso.asp?incidente=4678356&numeroProcesso=855178&classeProcesso=RE&numeroTema=793",
        edition: "Repercussão Geral — RE 855.178",
        published_on: (2019, 5, 23),
    },
    CuratedSpec {
        court: "STF",
        kind: "repercussao_geral",
        identifier: "Tema 69",
        title: "Exclusão do ICMS da base de cálculo do PIS e da COFINS",
        enunciado: "O ICMS não compõe a base de cálculo para a incidência do PIS e da COFINS.",
        source_url: "https://portal.stf.jus.br/jurisprudenciaRepercussao/verAndamentoProcesso.asp?incidente=2585258&numeroProcesso=574706&classeProcesso=RE&numeroTema=69",
        edition: "Repercussão Geral — RE 574.706",
        published_on: (2017, 3, 15),
    },
    CuratedSpec {
        court: "STJ",
        kind: "sumula",
        identifier: "Súmula 297",
        title: "Aplicação do Código de Defesa do Consumidor às instituições financeiras",
        enunciado: "O Código de Defesa do Consumidor é aplicável às instituições financeiras.",
        source_url: "https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=%27297%27.num.",
        edition: "DJ 09/09/2004",
        published_on: (2004, 9, 9),
    },
    CuratedSpec {
        court: "STJ",
        kind: "sumula",
        identifier: "Súmula 382",
        title: "Taxa de juros remuneratórios superior a 12% ao ano",
        enunciado: "A estipulação de juros remuneratórios superiores a 12% ao ano, por si só, não indica abusividade.",
        source_url: "https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=%27382%27.num.",
        edition: "DJe 08/06/2009",
        published_on: (2009, 6, 8),
    },
    CuratedSpec {
        court: "STJ",
        kind: "sumula",
        identifier: "Súmula 385",
        title: "Inscrição preexistente legítima e indenização por dano moral em cadastro restritivo",
        enunciado: "Da anotação irregular em cadastro de proteção ao crédito, não cabe indenização por dano moral, quando preexistente legítima inscrição, ressalvado o direito ao cancelamento.",
        source_url: "https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=%27385%27.num.",
        edition: "DJe 08/06/2009",
        published_on: (2009, 6, 8),
    },
    CuratedSpec {
        court: "STJ",
        kind: "sumula",
        identifier: "Súmula 479",
        title: "Responsabilidade objetiva das instituições financeiras por fortuito interno e fraudes",
        enunciado: "As instituições financeiras respondem objetivamente pelos danos gerados por fortuito interno relativo a fraudes e delitos praticados por terceiros no âmbito de operações bancárias.",
        source_url: "https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=%27479%27.num.",
        edition: "DJe 01/08/2012",
        published_on: (2012, 8, 1),
    },
    CuratedSpec {
        court: "STJ",
        kind: "sumula",
        identifier: "Súmula 548",
        title: "Exclusão de registro de inadimplente pelo credor após quitação da dívida",
        enunciado: "Incumbe ao credor a exclusão do registro da dívida em nome do devedor no cadastro de inadimplentes no prazo de cinco dias úteis, a partir do integral e efetivo pagamento do débito.",
        source_url: "https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=%27548%27.num.",
        edition: "DJe 19/10/2015",
        published_on: (2015, 10, 19),
    },
    CuratedSpec {
        court: "STJ",
        kind: "tema_repetitivo",
        identifier: "Tema 1076",
        title: "Fixação de honorários advocatícios por apreciação equitativa em causas de valor elevado",
        enunciado: "A fixação dos honorários por apreciação equitativa não é permitida quando os valores da condenação, da causa ou o proveito econômico da demanda forem elevados. É obrigatória nesses casos a observância dos percentuais previstos nos §§ 2º ou 3º do artigo 85 do CPC.",
        source_url: "https://processo.stj.jus.br/repetitivos/temas_repetitivos/pesquisa.jsp?novaConsulta=true&tipo_pesquisa=T&cod_tema_inicial=1076&cod_tema_final=1076",
        edition: "Temas Repetitivos — REsp 1.850.512/SP",
        published_on: (2022, 5, 31),
    },
    CuratedSpec {
        court: "STJ",
        kind: "tema_repetitivo",
        identifier: "Tema 988",
        title: "Taxatividade mitigada do rol do art. 1.015 do CPC para agravo de instrumento",
        enunciado: "O rol do art. 1.015 do CPC é de taxatividade mitigada, por isso admite a interposição de agravo de instrumento quando verificada a urgência decorrente da inutilidade do julgamento da questão no recurso de apelação.",
        source_url: "https://processo.stj.jus.br/repetitivos/temas_repetitivos/pesquisa.jsp?novaConsulta=true&tipo_pesquisa=T&cod_tema_inicial=988&cod_tema_final=988",
        edition: "Temas Repetitivos — REsp 1.704.520/MT",
        published_on: (2018, 12, 19),
    },
    CuratedSpec {
        court: "STJ",
        kind: "tese",
        identifier: "Edição 125 — Tese 1",
        title: "Responsabilidade civil por dano moral e recusa indevida de cobertura por plano de saúde",
        enunciado: "A recusa indevida ou injustificada, pela operadora de plano de saúde, em autorizar a cobertura financeira de tratamento médico a que esteja legal ou contratualmente obrigada, enseja reparação a título de dano moral.",
        source_url: "https://scon.stj.jus.br/SCON/jt/toc.jsp?edicao=EDI%C7%C3O+N.+125",
        edition: "Jurisprudência em Teses — Edição 125",
        published_on: (2019, 5, 10),
    },
];
