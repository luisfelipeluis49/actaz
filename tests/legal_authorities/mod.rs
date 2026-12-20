use app::models::Firm;
use app::services::legal_authorities::AuthorityImportRecord;
use laravel::model::update;
use laravel::time::{Timestamp, civil::Date};

mod agent_tool;
mod eval_queries;
mod http;
mod provenance;
mod refresh;

pub fn ts(seconds: i64) -> Timestamp {
    Timestamp::from_second(seconds).expect("valid test timestamp")
}

pub fn sample_record(
    court: &str,
    kind: &str,
    identifier: &str,
    title: &str,
    enunciado: &str,
    source_url: &str,
) -> AuthorityImportRecord {
    AuthorityImportRecord {
        court: court.to_string(),
        kind: kind.to_string(),
        identifier: identifier.to_string(),
        title: title.to_string(),
        enunciado: enunciado.to_string(),
        source_url: source_url.to_string(),
        edition: "DJe 01/06/2020".to_string(),
        published_on: Date::constant(2020, 6, 1),
        validity_status: "nao_verificada".to_string(),
        validity_checked_at: None,
        retrieved_at: ts(1_766_188_800),
        text_sha256: None,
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
