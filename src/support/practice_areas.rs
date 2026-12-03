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

pub fn is_practice_area(slug: &str) -> bool {
    PRACTICE_AREAS.iter().any(|(s, _)| *s == slug)
}
