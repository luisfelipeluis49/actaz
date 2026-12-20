use app::models::case_act_explanation::ACT_KINDS;
use app::services::case_act_explanations::guard::{
    GuardVerdict, STATIC_DISCLAIMER_PT, StructuredActFacts, static_fallback_explanation, verify_numeric_facts,
};

fn base_facts() -> StructuredActFacts {
    StructuredActFacts {
        act_kind: "despacho".to_string(),
        act_date: Some("2026-12-20".to_string()),
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
        court: Some("TJSP".to_string()),
        summary_excerpt: "Despacho publicado em 20/12/2026 determinando manifestação em 15 dias sobre o valor de R$ 10.000,00 (art. 350 do CPC).".to_string(),
        extra_allowed_facts: vec!["2026-12-20".to_string()],
    }
}

#[test]
fn guard_accepts_grounded_dates_in_all_ptbr_formats_and_grounded_facts() {
    let facts = base_facts();
    let candidate = "Em 20 de dezembro de 2026 (20/12/2026), o juízo do TJSP proferiu despacho no processo \
        0001234-56.2026.8.26.0100 concedendo 15 dias para manifestação sobre R$ 10.000,00, conforme art. 350.";
    assert_eq!(verify_numeric_facts(candidate, &facts), GuardVerdict::Passed);
}

#[test]
fn guard_rejects_injected_date_number_currency_percent_cnj_and_article() {
    let facts = base_facts();
    let cases = [
        ("O prazo vence em 15/08/2027.", "15/08/2027"),
        ("Você tem 30 dias para responder.", "30"),
        ("A condenação foi de R$ 50.000,00.", "R$ 50.000,00"),
        ("Incide multa de 20% sobre o débito.", "20%"),
        (
            "Refere-se ao processo 9999999-99.2026.8.26.0100.",
            "9999999-99.2026.8.26.0100",
        ),
        ("Fundamentado no art. 927 e na Lei 9.999/2025.", "art. 927"),
    ];
    for (candidate, expected_token) in cases {
        match verify_numeric_facts(candidate, &facts) {
            GuardVerdict::Rejected { rejected_tokens } => {
                assert!(
                    rejected_tokens.iter().any(|t| t == expected_token),
                    "expected {expected_token:?} in {rejected_tokens:?} for candidate {candidate:?}"
                );
            }
            GuardVerdict::Passed => panic!("expected rejection for {candidate:?}"),
        }
    }
}

#[test]
fn all_static_fallback_templates_pass_numeric_guard_and_carry_disclaimer() {
    for kind in ACT_KINDS {
        let mut facts = base_facts();
        facts.act_kind = kind.to_string();
        let fallback = static_fallback_explanation(&facts);
        assert!(
            fallback.contains(STATIC_DISCLAIMER_PT),
            "fallback for {kind} must include neutral disclaimer"
        );
        assert_eq!(
            verify_numeric_facts(&fallback, &facts),
            GuardVerdict::Passed,
            "fallback for {kind} must pass numeric-fact guard"
        );
    }
}

fn date_only_facts() -> StructuredActFacts {
    StructuredActFacts {
        act_kind: "despacho".to_string(),
        act_date: Some("2026-12-20".to_string()),
        case_number: None,
        court: Some("TJSP".to_string()),
        summary_excerpt: "Despacho de mero expediente.".to_string(),
        extra_allowed_facts: Vec::new(),
    }
}

#[test]
fn guard_never_leaks_date_components_into_standalone_numbers() {
    let facts = date_only_facts();
    assert_eq!(
        verify_numeric_facts("Em 20/12/2026 o juízo proferiu despacho.", &facts),
        GuardVerdict::Passed
    );
    let hallucinated = [
        "Você tem 20 dias para responder.",
        "O pagamento ocorre em 12 meses.",
        "Multa de 20 reais por atraso.",
        "Desconto de 20 % sobre o valor.",
        "Refere-se à 12ª parcela.",
        "Prazo marcado para 20/12.",
        "Audiência às 12 horas.",
        "Conforme art. nº 12 do código.",
        "Veja §§ 12 e 20 do regulamento.",
    ];
    for candidate in hallucinated {
        assert!(
            matches!(verify_numeric_facts(candidate, &facts), GuardVerdict::Rejected { .. }),
            "expected rejection for leaked date component: {candidate:?}"
        );
    }
}

#[test]
fn guard_rejects_non_ascii_digits_written_numbers_roman_numerals_and_hardened_patterns() {
    let facts = date_only_facts();
    let cases = [
        "O prazo é de ١٥ dias.",
        "O prazo é de １５ dias.",
        "Referência ¹⁵ no processo.",
        "Desconto de ½ do valor.",
        "Você tem quinze dias para responder.",
        "A condenação foi de dez mil reais.",
        "Incidirá cinquenta por cento de multa.",
        "Aplica-se o inciso IX ao caso.",
        "Fração de 0.500 aplicada.",
        "Audiência marcada para 14h30min.",
        "Conforme Lei Complementar 95.",
        "Baseado no art. 1.022 do CPC/15.",
        "Data inválida 2026-02-31 registrada.",
    ];
    for candidate in cases {
        assert!(
            matches!(verify_numeric_facts(candidate, &facts), GuardVerdict::Rejected { .. }),
            "expected rejection for {candidate:?}"
        );
    }
}

#[test]
fn guard_distinguishes_leading_zero_decimals_and_allows_grounded_hardened_tokens() {
    let mut facts = date_only_facts();
    facts.summary_excerpt =
        "Audiência às 14:30:00 conforme art. 1.022, Lei Complementar 95, inciso IX, fator 0,5 e 500 unidades."
            .to_string();
    assert_eq!(
        verify_numeric_facts(
            "Audiência às 14h30min com base no art. 1022, Lei Complementar 95, inciso IX e fator 0.500.",
            &facts,
        ),
        GuardVerdict::Passed
    );
    let mut only_500 = date_only_facts();
    only_500.summary_excerpt = "Valor de 500 unidades.".to_string();
    assert!(
        matches!(
            verify_numeric_facts("Fator 0.500 aplicado.", &only_500),
            GuardVerdict::Rejected { .. }
        ),
        "0.500 must be normalized as 0.5, not 500"
    );
}
