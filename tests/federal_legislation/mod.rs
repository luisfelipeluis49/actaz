use app::models::Firm;
use app::services::federal_legislation::{ArticleImportRecord, NormImportRecord};
use laravel::model::update;
use laravel::time::Timestamp;

mod agent_tools;
mod http;
mod quality_and_provenance;
mod refresh;
mod regressions;

pub fn ts(seconds: i64) -> Timestamp {
    Timestamp::from_second(seconds).expect("valid test timestamp")
}

pub fn sample_article(key: &str, label: &str, caput: &str, url: &str) -> ArticleImportRecord {
    ArticleImportRecord {
        article_key: key.to_string(),
        article_label: label.to_string(),
        caput: caput.to_string(),
        paragraphs: Vec::new(),
        incisos: Vec::new(),
        full_text: format!("{label}. {caput}"),
        revoked: false,
        revoked_by: None,
        redacao_dada_por: None,
        source_url: url.to_string(),
        content_sha256: None,
        fetched_at: ts(1_766_188_800),
    }
}

pub fn sample_norm(urn: &str, code: &str, number: &str, year: i32, url: &str) -> NormImportRecord {
    NormImportRecord {
        urn: urn.to_string(),
        norm_type: "lei_ordinaria".to_string(),
        code: code.to_string(),
        number: number.to_string(),
        year,
        title: format!("Lei de Teste {code}"),
        ementa: "Dispõe sobre normas federais de teste.".to_string(),
        source_url: url.to_string(),
        content_sha256: None,
        validity_status: "nao_verificada".to_string(),
        validity_checked_at: None,
        fetched_at: ts(1_766_188_800),
        articles: vec![sample_article(
            "1",
            "Art. 1º",
            "Esta Lei institui regras de referência para testes offline.",
            &format!("{url}#art1"),
        )],
    }
}

pub async fn enable_erp_ai(firm: &mut Firm) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_enabled = true;
    identity.erp_ai_auto_run_read_only = true;
    update!(firm {
        public_site_identity: Some(identity),
    })
    .await?;
    Ok(())
}
