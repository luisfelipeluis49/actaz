//! Practice areas shared by the public website and the case registry.

/// Practice areas: (slug, pt-BR title). Slugs are stored in `legal_cases.practice_area`.
pub const PRACTICE_AREAS: &[(&str, &str)] = &[
    ("direito-empresarial", "Direito Empresarial"),
    ("direito-do-trabalho", "Direito do Trabalho"),
    ("direito-tributario", "Direito Tributário"),
    ("direito-societario", "Direito Societário"),
    ("recuperacao-judicial-e-falencia", "Recuperação Judicial e Falência"),
    ("direito-do-consumidor", "Direito do Consumidor"),
    ("direito-imobiliario", "Direito Imobiliário"),
    ("direito-administrativo", "Direito Administrativo"),
];

/// Says in plain words what the field of law covers. A definition, never a claim about a firm (Provimento OAB
/// 205/2021).
pub fn practice_area_summary(slug: &str) -> &'static str {
    match slug {
        "direito-empresarial" => "Trata da atividade das empresas: contratos, obrigações e relações comerciais.",
        "direito-do-trabalho" => "Trata das relações entre empregados e empregadores, individuais e coletivas.",
        "direito-tributario" => "Trata de impostos, taxas e contribuições, na esfera administrativa e na judicial.",
        "direito-societario" => "Trata da constituição e da alteração de sociedades e das relações entre sócios.",
        "recuperacao-judicial-e-falencia" => {
            "Trata dos procedimentos da Lei 11.101/2005 para empresas em crise e seus credores."
        }
        "direito-do-consumidor" => "Trata das relações entre consumidores e fornecedores de produtos e serviços.",
        "direito-imobiliario" => "Trata de compra, venda, locação, registro e uso de imóveis.",
        "direito-administrativo" => {
            "Trata das relações com a administração pública, como licitações, contratos e servidores."
        }
        _ => "",
    }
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
}
