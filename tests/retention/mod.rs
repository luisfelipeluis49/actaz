//! Retention periods and the view-log trigger (#105, #81 round 2 F5 and I11; ADR 0019).
//!
//! Periods (#81 F5): publication text linked to a case, and manually entered STF texts, 5 years after the case's final
//! archiving (`closed_on`); credential reveals, 5 years after each reveal; sealed-case views, 5 years after the view
//! or after the case's final archiving, whichever is later. Lei 13.709/2018 (LGPD) Art. 16: "Os dados pessoais serão
//! eliminados após o término de seu tratamento […], autorizada a conservação para as seguintes finalidades: I -
//! cumprimento de obrigação legal ou regulatória pelo controlador; […]".

use app::models::{Firm, LegalCase, Publication, PublicationRevision, SealedCaseView, User};
use app::services::retention::{self};
use laravel::db;
use laravel::model::create;
use laravel::time::{ToSpan, civil};
use serde_json::json;

mod erasure;
mod publications;
mod view_log;

const PUBLICATION_TEXT: &str = "Intimação para manifestação em 15 dias";

async fn firm() -> laravel::Result<Firm> {
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm"))
}

async fn admin() -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin"))
}

fn years_ago(years: i64) -> civil::Date {
    retention::today()
        .expect("today")
        .checked_sub(years.years())
        .expect("date")
}

/// A case with this status and closing date.
async fn case(firm_id: i64, status: &str, closed_on: Option<civil::Date>) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm_id,
        status: status,
        closed_on: closed_on,
    })
    .await
}

/// A publication linked to `legal_case`, with one revision.
async fn linked_publication(legal_case: &LegalCase, source: &str) -> laravel::Result<Publication> {
    let publication = create!(Publication::factory() {
        firm_id: legal_case.firm_id,
        source: source,
        raw_text: format!("<p>{PUBLICATION_TEXT}</p>"),
        raw_payload: json!({ "texto": PUBLICATION_TEXT }),
        source_url: Some("https://comunicaapi.pje.jus.br/api/v1/comunicacao/1/certidao".to_string()),
        legal_case_id: Some(legal_case.id),
        status: "matched",
    })
    .await?;
    create!(PublicationRevision {
        firm_id: legal_case.firm_id,
        publication_id: publication.id,
        raw_payload: json!({ "texto": PUBLICATION_TEXT }),
        content_sha256: "1".repeat(64),
    })
    .await?;
    Ok(publication)
}

async fn revisions(publication_id: i64) -> laravel::Result<usize> {
    Ok(PublicationRevision::query()
        .filter(PublicationRevision::publication_id.eq(publication_id))
        .get()
        .await?
        .len())
}

fn is_scrubbed(publication: &Publication) -> bool {
    publication.content_purged_at.is_some()
        && publication.raw_text.is_empty()
        && publication.raw_payload == json!({})
        && publication.sealed_content.is_none()
        && publication.source_url.is_none()
}

/// Inserts a view `years` years (and one day) ago, bypassing the model to set the date.
async fn view(legal_case: &LegalCase, user_id: i64, years: i64) -> laravel::Result<i64> {
    let firm_id = legal_case.firm_id;
    let case_id = legal_case.id;
    let interval = format!("{years} years 1 day");
    let id: Option<i64> = db::query!(
        "INSERT INTO sealed_case_views (firm_id, legal_case_id, user_id, surface, viewed_at) \
         VALUES ({firm_id}, {case_id}, {user_id}, 'dossier', now() AT TIME ZONE 'UTC' - {interval}::interval) RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    Ok(id.expect("view id"))
}

async fn view_exists(id: i64) -> laravel::Result<bool> {
    SealedCaseView::query().filter(SealedCaseView::id.eq(id)).exists().await
}

/// A sealed case whose own view rows can be written: a factory case marked sealed.
async fn sealed_case(
    firm_id: i64,
    admin_id: i64,
    status: &str,
    closed_on: Option<civil::Date>,
) -> laravel::Result<LegalCase> {
    let mut legal_case = case(firm_id, status, closed_on).await?;
    legal_case.seal(admin_id).await?;
    Ok(legal_case)
}
