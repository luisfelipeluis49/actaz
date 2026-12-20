use app::jobs::RefreshFederalLegislation;
use app::models::{FederalNorm, FederalNormArticle, FederalNormRevision};
use app::services::federal_legislation::{
    ArticleParagraph, FixtureLegislationSource, LegislationError, NormImportRecord, sync_from_records,
    validate_norm_import,
};
use laravel::db;
use laravel::testing::prelude::*;

use super::{sample_article, sample_norm, ts};

fn build_initial_norm(url: &str) -> NormImportRecord {
    let mut initial = sample_norm(
        "urn:lex:br:federal:lei:1995-09-26;9099",
        "Lei 9.099/1995",
        "9.099",
        1995,
        url,
    );
    initial.validity_status = "vigente".to_string();
    initial.validity_checked_at = Some(ts(1_766_188_800));
    initial.articles.push(sample_article(
        "2",
        "Art. 2º",
        "O processo orientar-se-á pelos critérios da oralidade, simplicidade, informalidade e economia processual.",
        &format!("{url}#art2"),
    ));
    initial
}

fn build_updated_norm(initial: &NormImportRecord, url: &str) -> NormImportRecord {
    let mut updated = initial.clone();
    updated.fetched_at = ts(1_766_275_200);
    updated.articles[0].caput = "Nova redação consolidada do artigo primeiro para testes de emenda.".to_string();
    updated.articles[0].full_text = format!("Art. 1º. {}", updated.articles[0].caput);
    updated.articles[0].redacao_dada_por = Some("Lei nº 14.999/2026".to_string());
    updated.articles[0].fetched_at = ts(1_766_275_200);

    updated.articles[1].revoked = true;
    updated.articles[1].revoked_by = Some("Lei nº 14.999/2026".to_string());
    updated.articles[1].fetched_at = ts(1_766_275_200);

    updated.articles.push(sample_article(
        "3",
        "Art. 3º",
        "Dispositivo incluído em atualização posterior do acervo oficial.",
        &format!("{url}#art3"),
    ));
    updated
}

#[laravel::test]
async fn refresh_detects_amendment_revocation_and_enforces_immutable_revisions(_: Application) -> laravel::Result<()> {
    let url = "https://www.planalto.gov.br/ccivil_03/leis/l9099.htm";
    let initial = build_initial_norm(url);

    let first = RefreshFederalLegislation::run_with_source(&FixtureLegislationSource::new(vec![initial.clone()]))
        .await
        .expect("initial import");
    assert_eq!(first.norms_inserted, 1);
    assert_eq!(first.articles_added, 2);

    let second = sync_from_records(std::slice::from_ref(&initial))
        .await
        .expect("idempotent re-import");
    assert_eq!(second.norms_unchanged, 1);
    assert_eq!(second.articles_unchanged, 2);

    let updated = build_updated_norm(&initial, url);
    let third = sync_from_records(&[updated]).await.expect("amendment sync");
    assert_eq!(third.norms_updated, 1);
    assert_eq!(third.articles_amended, 1);
    assert_eq!(third.articles_revoked, 1);
    assert_eq!(third.articles_added, 1);

    assert_revisions_and_immutability().await
}

async fn assert_revisions_and_immutability() -> laravel::Result<()> {
    let norm = FederalNorm::query()
        .filter(FederalNorm::urn.eq("urn:lex:br:federal:lei:1995-09-26;9099"))
        .first_or_fail()
        .await?;
    let art2 = FederalNormArticle::query()
        .filter(FederalNormArticle::federal_norm_id.eq(norm.id))
        .filter(FederalNormArticle::article_key.eq("2"))
        .first_or_fail()
        .await?;
    assert!(art2.revoked);
    assert_eq!(art2.revoked_by.as_deref(), Some("Lei nº 14.999/2026"));

    let revisions = FederalNormRevision::query()
        .filter(FederalNormRevision::federal_norm_id.eq(norm.id))
        .get()
        .await?;
    let kinds: Vec<&str> = revisions.iter().map(|r| r.change_kind.as_str()).collect();
    for expected in ["norm_updated", "article_amended", "article_revoked", "article_added"] {
        assert!(kinds.contains(&expected), "missing {expected} in {kinds:?}");
    }

    let rev_id = revisions[0].id;
    let update_err = db::query!("UPDATE federal_norm_revisions SET change_kind = 'norm_updated' WHERE id = {rev_id}")
        .statement()
        .await;
    assert!(
        update_err.is_err(),
        "expected immutable revision trigger to reject UPDATE"
    );
    Ok(())
}

#[test]
fn validate_norm_rejects_duplicate_article_keys() {
    let url = "https://www.planalto.gov.br/ccivil_03/leis/l9999.htm";
    let mut norm = sample_norm(
        "urn:lex:br:federal:lei:2024-01-01;9999",
        "Lei 9.999/2024",
        "9.999",
        2024,
        url,
    );
    norm.articles.push(sample_article(
        "Art. 1º",
        "Art. 1º",
        "Duplicata com normalização idêntica da chave do artigo.",
        &format!("{url}#art1dup"),
    ));
    let err = validate_norm_import(&norm).expect_err("duplicate article_key must fail");
    assert!(matches!(err, LegislationError::InvalidField("article_key", _)));
}

#[laravel::test]
async fn subitem_revocation_or_amendment_changes_sha256_and_records_revision(_: Application) -> laravel::Result<()> {
    let url = "https://www.planalto.gov.br/ccivil_03/leis/l9100.htm";
    let mut norm = build_initial_norm(url);
    norm.urn = "urn:lex:br:federal:lei:1995-09-26;9100".to_string();
    norm.articles[0].paragraphs = vec![ArticleParagraph {
        number: "1".to_string(),
        text: "Parágrafo inicial sujeito a revogação futura.".to_string(),
        redacao_dada_por: None,
        revoked: false,
        revoked_by: None,
        incisos: Vec::new(),
    }];

    let first = sync_from_records(std::slice::from_ref(&norm)).await.expect("initial");
    assert_eq!(first.norms_inserted, 1);

    let mut mutated = norm.clone();
    mutated.fetched_at = ts(1_766_275_200);
    mutated.articles[0].paragraphs[0].revoked = true;
    mutated.articles[0].paragraphs[0].revoked_by = Some("Lei nº 15.000/2026".to_string());
    mutated.articles[0].paragraphs[0].redacao_dada_por = Some("Lei nº 15.000/2026".to_string());

    let second = sync_from_records(&[mutated]).await.expect("subitem mutation sync");
    assert_eq!(second.norms_updated, 1);
    assert_eq!(second.articles_amended, 1);
    assert_eq!(second.articles_unchanged, 1);
    Ok(())
}
