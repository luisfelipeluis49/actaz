use app::services::legal_authorities::{
    AuthoritySearchFilters, FixtureAuthoritySource, search_authorities, sync_from_source,
};
use laravel::testing::prelude::*;

/// Hand-judged pt-BR legal evaluation queries against the curated 14-authority STF/STJ corpus.
const EVAL_CASES: &[(&str, Option<&str>, &str)] = &[
    (
        "vedação nepotismo nomeação parente cargo comissão",
        Some("STF"),
        "Súmula Vinculante 13",
    ),
    (
        "acesso defensor elementos de prova inquérito policial",
        Some("STF"),
        "Súmula Vinculante 14",
    ),
    (
        "prisão civil depositário infiel ilícita",
        Some("STF"),
        "Súmula Vinculante 25",
    ),
    (
        "administração anular próprios atos ilegais revogar autotutela",
        Some("STF"),
        "Súmula 473",
    ),
    ("exclusão ICMS base de cálculo PIS COFINS", Some("STF"), "Tema 69"),
    (
        "responsabilidade solidária entes federados saúde",
        Some("STF"),
        "Tema 793",
    ),
    (
        "juros remuneratórios superiores 12% abusividade",
        Some("STJ"),
        "Súmula 382",
    ),
    (
        "inscrição preexistente cadastro proteção crédito dano moral",
        Some("STJ"),
        "Súmula 385",
    ),
    (
        "fraudes fortuito interno operações bancárias responsabilidade objetiva",
        Some("STJ"),
        "Súmula 479",
    ),
    (
        "honorários apreciação equitativa valor elevado art 85 CPC",
        Some("STJ"),
        "Tema 1076",
    ),
];

#[laravel::test]
async fn curated_corpus_achieves_high_top3_recall_on_hand_judged_queries(_: Application) -> laravel::Result<()> {
    let curated = FixtureAuthoritySource::curated();
    let report = sync_from_source(&curated).await.expect("seed curated corpus");
    assert!(report.inserted >= 12, "expected at least 12 curated authorities");
    assert_eq!(report.rejected, 0);

    let mut hits_in_top3 = 0usize;
    for &(query, court, expected_identifier) in EVAL_CASES {
        let filters = AuthoritySearchFilters {
            court: court.map(str::to_string),
            kind: None,
            validity_status: None,
            limit: 3,
        };
        let results = search_authorities(query, &filters).await?;
        let found = results.iter().any(|hit| hit.identifier == expected_identifier);
        if found {
            hits_in_top3 += 1;
        }
    }

    let recall = hits_in_top3 as f64 / EVAL_CASES.len() as f64;
    assert!(
        recall >= 0.90,
        "top-3 recall fell below 0.90: got {hits_in_top3}/{} ({recall:.2})",
        EVAL_CASES.len()
    );
    Ok(())
}
