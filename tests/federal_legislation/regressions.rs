use app::models::{AgentRun, AgentSession, AgentSubtask, User};
use app::services::agent_runtime::SubagentType;
use app::services::agent_runtime::tools::{ToolExecutionOutput, execute_tool};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, ToolCall,
};
use app::services::federal_legislation::{
    ArticleAlinea, ArticleImportRecord, ArticleInciso, ArticleParagraph, FixtureLegislationSource, NormImportRecord,
    ReadArticleHit, ReadArticleOutcome, ReadArticleRequest, read_article, sync_from_records, sync_from_source,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use crate::common::agents::setup_firm_and_admin;

use super::{sample_norm, ts};

struct NoopProvider;

impl LlmProvider for NoopProvider {
    fn complete<'a>(&'a self, _request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

async fn seed_prazos_subtask(firm_id: i64, user_id: i64) -> laravel::Result<(AgentRun, AgentSubtask)> {
    let session = create!(AgentSession {
        firm_id,
        user_id,
        legal_case_id: None,
        title_encrypted: "Regressão legislação".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id,
        session_id: session.id,
        user_id,
        legal_case_id: None,
        status: "running".to_string(),
        prompt_encrypted: "Consultar artigo".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let sub = create!(AgentSubtask {
        firm_id,
        run_id: run.id,
        agent_type: SubagentType::Prazos.as_str().to_string(),
        objective_encrypted: "Consultar artigo".to_string(),
        status: "running".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;
    Ok((run, sub))
}

async fn run_ler_artigo(admin: &User, firm_id: i64, arguments: Value) -> laravel::Result<ToolExecutionOutput> {
    let (run, sub) = seed_prazos_subtask(firm_id, admin.id).await?;
    let call = ToolCall {
        id: "t".to_string(),
        name: "ler_artigo".to_string(),
        arguments,
    };
    execute_tool(
        admin,
        firm_id,
        run.id,
        sub.id,
        SubagentType::Prazos,
        None,
        &NoopProvider,
        "embed-fake",
        &call,
    )
    .await
}

#[laravel::test]
async fn ler_artigo_rejects_pii_and_overlong_values_in_all_five_params(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    sync_from_source(&FixtureLegislationSource::curated())
        .await
        .expect("seed");

    let cpf = "52998224725";
    for args in [
        json!({ "norm": "LGPD", "article": "18", "paragraph": format!("§ 1º CPF {cpf}") }),
        json!({ "norm": "LGPD", "article": "18", "inciso": format!("I cliente {cpf}") }),
        json!({ "norm": "LGPD", "article": "33", "inciso": "II", "alinea": format!("a {cpf}") }),
    ] {
        let out = run_ler_artigo(&admin, firm.id, args).await?;
        assert_eq!(out.outcome, "error");
        let err = out.result["error"].as_str().unwrap_or("");
        assert!(err.contains("nunca dados pessoais"));
        assert!(!err.contains(cpf), "error must never echo raw PII");
    }

    let long_val = "a".repeat(201);
    for args in [
        json!({ "norm": long_val, "article": "18" }),
        json!({ "norm": "LGPD", "article": "18", "paragraph": "1".repeat(201) }),
        json!({ "norm": "LGPD", "article": "18", "inciso": "I".repeat(201) }),
        json!({ "norm": "LGPD", "article": "33", "inciso": "II", "alinea": "a".repeat(201) }),
    ] {
        let out = run_ler_artigo(&admin, firm.id, args).await?;
        assert_eq!(out.outcome, "error");
        assert!(out.result["error"].as_str().unwrap_or("").contains("200 caracteres"));
    }
    Ok(())
}

fn revoked_paragraph_fixture() -> ArticleParagraph {
    let alinea = ArticleAlinea {
        letter: "a".to_string(),
        text: "Alínea subordinada ao inciso do parágrafo revogado.".to_string(),
        redacao_dada_por: None,
        revoked: false,
        revoked_by: None,
    };
    let inciso = ArticleInciso {
        number: "I".to_string(),
        text: "Inciso subordinado ao parágrafo revogado.".to_string(),
        redacao_dada_por: None,
        revoked: false,
        revoked_by: None,
        alineas: vec![alinea],
    };
    ArticleParagraph {
        number: "2".to_string(),
        text: "Parágrafo revogado integralmente.".to_string(),
        redacao_dada_por: Some("Lei nº 13.000/2015".to_string()),
        revoked: true,
        revoked_by: Some("Lei nº 14.500/2023".to_string()),
        incisos: vec![inciso],
    }
}

fn build_revoked_paragraph_norm() -> NormImportRecord {
    let url = "https://www.planalto.gov.br/ccivil_03/leis/l9200.htm";
    let mut norm = sample_norm(
        "urn:lex:br:federal:lei:2010-05-01;9200",
        "Lei 9.200/2010",
        "9.200",
        2010,
        url,
    );
    norm.validity_status = "parcialmente_revogada".to_string();
    norm.validity_checked_at = Some(ts(1_766_188_800));
    norm.articles = vec![ArticleImportRecord {
        article_key: "10".to_string(),
        article_label: "Art. 10".to_string(),
        caput: "Artigo de referência com parágrafo revogado contendo incisos e alíneas.".to_string(),
        paragraphs: vec![revoked_paragraph_fixture()],
        incisos: Vec::new(),
        full_text: "Art. 10. Artigo de referência com parágrafo revogado contendo incisos e alíneas.".to_string(),
        revoked: false,
        revoked_by: None,
        redacao_dada_por: None,
        source_url: format!("{url}#art10"),
        content_sha256: None,
        fetched_at: ts(1_766_188_800),
    }];
    norm
}

#[laravel::test]
async fn revoked_parent_paragraph_propagates_to_child_inciso_and_alinea(_: Application) -> laravel::Result<()> {
    sync_from_records(&[build_revoked_paragraph_norm()])
        .await
        .expect("seed revoked paragraph norm");

    for alinea in [None, Some("a".to_string())] {
        let req = ReadArticleRequest {
            norm: "Lei 9.200/2010".to_string(),
            article: "10".to_string(),
            paragraph: Some("2".to_string()),
            inciso: Some("I".to_string()),
            alinea,
        };
        let ReadArticleOutcome::Found(hit) = read_article(&req).await.expect("read") else {
            panic!("expected found sub-item");
        };
        assert!(hit.revoked, "parent paragraph revocation must propagate");
        assert_eq!(hit.validity_status, "revogada");
        assert_eq!(hit.revoked_by.as_deref(), Some("Lei nº 14.500/2023"));
        assert_eq!(hit.redacao_dada_por.as_deref(), Some("Lei nº 13.000/2015"));
        assert!(hit.warnings.iter().any(|w| w.contains("Lei nº 14.500/2023")));
    }
    Ok(())
}

fn plain_paragraph(number: &str, text: &str) -> ArticleParagraph {
    ArticleParagraph {
        number: number.to_string(),
        text: text.to_string(),
        redacao_dada_por: None,
        revoked: false,
        revoked_by: None,
        incisos: Vec::new(),
    }
}

fn build_cf_norm() -> NormImportRecord {
    let cf_url = "https://www.planalto.gov.br/ccivil_03/constituicao/constituicao.htm";
    let mut cf = sample_norm(
        "urn:lex:br:federal:constituicao:1988-10-05;1988",
        "CF/1988",
        "1988",
        1988,
        cf_url,
    );
    cf.norm_type = "constituicao".to_string();
    cf.title = "Constituição da República Federativa do Brasil".to_string();
    cf.validity_status = "vigente".to_string();
    cf.validity_checked_at = Some(ts(1_766_188_800));
    cf.articles[0].article_key = "5".to_string();
    cf.articles[0].article_label = "Art. 5º".to_string();
    cf.articles[0].paragraphs = vec![
        plain_paragraph("9", "Nono parágrafo com numeração ordinal conforme LC 95/1998."),
        plain_paragraph(
            "10",
            "Décimo parágrafo com numeração cardinal sem ordinal conforme LC 95/1998.",
        ),
    ];
    cf
}

fn build_clt_norm() -> NormImportRecord {
    let clt_url = "https://www.planalto.gov.br/ccivil_03/decreto-lei/del5452.htm";
    let mut clt = sample_norm(
        "urn:lex:br:federal:decreto.lei:1943-05-01;5452",
        "CLT",
        "5.452",
        1943,
        clt_url,
    );
    clt.norm_type = "decreto_lei".to_string();
    clt.title = "Consolidação das Leis do Trabalho".to_string();
    clt.validity_status = "vigente".to_string();
    clt.validity_checked_at = Some(ts(1_766_188_800));
    clt
}

async fn read_found(norm: &str, article: &str, paragraph: Option<&str>) -> ReadArticleHit {
    let req = ReadArticleRequest {
        norm: norm.to_string(),
        article: article.to_string(),
        paragraph: paragraph.map(str::to_string),
        inciso: None,
        alinea: None,
    };
    match read_article(&req).await.expect("read article") {
        ReadArticleOutcome::Found(hit) => *hit,
        ReadArticleOutcome::NotFound { reason_pt_br } => panic!("expected found: {reason_pt_br}"),
    }
}

#[laravel::test]
async fn citation_formatting_follows_lc_95_1998_and_norm_types(_: Application) -> laravel::Result<()> {
    sync_from_records(&[build_cf_norm(), build_clt_norm()])
        .await
        .expect("seed cf and clt");

    let hit9 = read_found("CF/1988", "5", Some("9")).await;
    assert!(
        hit9.citation
            .starts_with("Constituição Federal de 1988 (CF/1988), Art. 5º, § 9º —")
    );

    let hit10 = read_found("CF/1988", "5", Some("10")).await;
    assert!(
        hit10
            .citation
            .starts_with("Constituição Federal de 1988 (CF/1988), Art. 5º, § 10 —")
    );
    assert!(!hit10.citation.contains("§ 10º"));

    let hit_clt = read_found("CLT", "1", None).await;
    assert!(hit_clt.citation.starts_with("Decreto-Lei 5.452/1943 (CLT), Art. 1º —"));
    Ok(())
}
