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
