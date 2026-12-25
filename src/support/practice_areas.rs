//! Practice areas shared by the public website and the case registry.

/// The area whose cases have criminal procedural deadlines (#519).
pub const CRIMINAL_AREA: &str = "direito-penal";

/// Practice areas: (slug, pt-BR title), in the order of the titles, as every list that a person chooses from shows
/// them. Slugs are stored in `legal_cases.practice_area`, stagnation rules and website content, so they never change.
pub const PRACTICE_AREAS: &[(&str, &str)] = &[
    ("direito-administrativo", "Direito Administrativo"),
    ("direito-ambiental", "Direito Ambiental"),
    ("direito-bancario", "Direito Bancário"),
    ("direito-civil", "Direito Civil"),
    ("direito-de-familia-e-sucessoes", "Direito de Família e Sucessões"),
    (
        "direito-digital-e-protecao-de-dados",
        "Direito Digital e Proteção de Dados",
    ),
    ("direito-do-consumidor", "Direito do Consumidor"),
    ("direito-do-trabalho", "Direito do Trabalho"),
    ("direito-eleitoral", "Direito Eleitoral"),
    ("direito-empresarial", "Direito Empresarial"),
    ("direito-imobiliario", "Direito Imobiliário"),
    ("direito-internacional", "Direito Internacional"),
    ("direito-medico-e-da-saude", "Direito Médico e da Saúde"),
    ("direito-penal", "Direito Penal"),
    ("direito-previdenciario", "Direito Previdenciário"),
    ("direito-societario", "Direito Societário"),
    ("direito-tributario", "Direito Tributário"),
    ("propriedade-intelectual", "Propriedade Intelectual"),
    ("recuperacao-judicial-e-falencia", "Recuperação Judicial e Falência"),
];

/// What each field of law covers, in plain words. A definition, never a claim about a firm (Provimento OAB 205/2021).
const SUMMARIES: &[(&str, &str)] = &[
    (
        "direito-administrativo",
        "Trata das relações com a administração pública, como licitações, contratos e servidores.",
    ),
    (
        "direito-ambiental",
        "Trata da proteção do meio ambiente: licenças, uso de recursos naturais e responsabilidade por danos.",
    ),
    (
        "direito-bancario",
        "Trata das relações com bancos e outras instituições financeiras: contas, empréstimos e garantias.",
    ),
    (
        "direito-civil",
        "Trata das relações entre pessoas: contratos, propriedade, obrigações e indenizações.",
    ),
    (
        "direito-de-familia-e-sucessoes",
        "Trata de casamento, união estável, divórcio, guarda, pensão alimentícia, inventário e testamento.",
    ),
    (
        "direito-digital-e-protecao-de-dados",
        "Trata das relações na internet e do tratamento de dados pessoais, que a Lei 13.709/2018 (LGPD) regula.",
    ),
    (
        "direito-do-consumidor",
        "Trata das relações entre consumidores e fornecedores de produtos e serviços.",
    ),
    (
        "direito-do-trabalho",
        "Trata das relações entre empregados e empregadores, individuais e coletivas.",
    ),
    (
        "direito-eleitoral",
        "Trata das eleições: candidaturas, propaganda, partidos e prestação de contas.",
    ),
    (
        "direito-empresarial",
        "Trata da atividade das empresas: contratos, obrigações e relações comerciais.",
    ),
    (
        "direito-imobiliario",
        "Trata de compra, venda, locação, registro e uso de imóveis.",
    ),
    (
        "direito-internacional",
        "Trata das relações que envolvem mais de um país: tratados, contratos, nacionalidade e cooperação judicial.",
    ),
    (
        "direito-medico-e-da-saude",
        "Trata das relações entre pacientes, profissionais de saúde, hospitais, planos de saúde e o SUS.",
    ),
    (
        "direito-penal",
        "Trata dos crimes, das penas e do processo penal, da investigação à execução da pena.",
    ),
    (
        "direito-previdenciario",
        "Trata de aposentadorias, pensões, auxílios e outros benefícios da previdência.",
    ),
    (
        "direito-societario",
        "Trata da constituição e da alteração de sociedades e das relações entre sócios.",
    ),
    (
        "direito-tributario",
        "Trata de impostos, taxas e contribuições, na esfera administrativa e na judicial.",
    ),
    (
        "propriedade-intelectual",
        "Trata de marcas, patentes, desenhos industriais, direitos autorais e programas de computador.",
    ),
    (
        "recuperacao-judicial-e-falencia",
        "Trata dos procedimentos da Lei 11.101/2005 para empresas em crise e seus credores.",
    ),
];

/// The definition of an area, empty for an unknown slug.
pub fn practice_area_summary(slug: &str) -> &'static str {
    SUMMARIES
        .iter()
        .find(|(area, _)| *area == slug)
        .map_or("", |(_, summary)| summary)
}

/// The pt-BR title of the area, for a text that a person reads.
pub fn practice_area_title(slug: &str) -> Option<&'static str> {
    PRACTICE_AREAS
        .iter()
        .find(|(known, _)| *known == slug)
        .map(|(_, title)| *title)
}

pub fn is_practice_area(slug: &str) -> bool {
    PRACTICE_AREAS.iter().any(|(s, _)| *s == slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_area_has_a_summary() {
        for (slug, _) in PRACTICE_AREAS {
            assert!(!practice_area_summary(slug).is_empty(), "{slug}");
        }
    }

    /// A slug is its title without accents and capitals, so the order of the slugs is the order of the titles.
    #[test]
    fn the_areas_are_in_the_order_of_their_titles() {
        assert!(PRACTICE_AREAS.is_sorted_by(|(one, _), (next, _)| one < next));
    }
}
