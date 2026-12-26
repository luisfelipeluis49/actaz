//! Publications of sealed cases (#28 with #27, ADR 0014): their text, payload and CNJ number are encrypted at rest
//! while the linked case is sealed, and only people who may see the case may read them.

use crate::common::encrypted::lose;
use app::models::{FirmUser, LegalCase, Profile, Publication, PublicationRevision, User};
use app::services::publications::FakePublicationSource;
use app::services::publications::import::{ImportPlan, import_for_firm};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::Value;

const PAGE: &str = include_str!("fixtures/djen/comunicacao.json");
const CANCELLED: &str = include_str!("fixtures/djen/cancelled_item.json");
const CASE_NUMBER: &str = "1000123-35.2024.8.26.0100";
/// A fragment of the fixture's text for item 900000001 (HTML-escaped as the tribunal sends it).
const TEXT_FRAGMENT: &str = "parte autora para manifesta";

struct World {
    admin: User,
    outsider: User,
    case: LegalCase,
    firm_id: i64,
}

async fn world(sealed: bool) -> laravel::Result<World> {
    let admin = user("admin@gammarogoncalves.com.br").await?;
    let firm_id = FirmUser::query()
        .filter(FirmUser::user_id.eq(admin.id))
        .first()
        .await?
        .expect("membership")
        .firm_id;
    let mut case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Guarda — processo sigiloso",
        case_number: Some(CASE_NUMBER.to_string()),
    })
    .await?;
    if sealed {
        case.seal(admin.id).await?;
    }

    // A lawyer of the firm who can see cases and publications but is not on the allow-list.
    let outsider = create!(User::factory() { email: "associado@gammarogoncalves.com.br" }).await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("AutonomousLawyer"))
        .first()
        .await?
        .expect("seeded profile");
    create!(FirmUser {
        firm_id: firm_id,
        user_id: outsider.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;

    Ok(World {
        admin,
        outsider,
        case,
        firm_id,
    })
}

async fn user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

fn items() -> Vec<Value> {
    let page: Value = serde_json::from_str(PAGE).expect("fixture");
    page["items"].as_array().cloned().expect("items")
}

fn plan() -> ImportPlan {
    ImportPlan {
        from: date(2026, 11, 26),
        to: date(2026, 12, 1),
        case_from: Some(date(2026, 11, 23)),
    }
}

async fn stored(firm_id: i64) -> laravel::Result<Publication> {
    Ok(Publication::query()
        .filter(Publication::firm_id.eq(firm_id) & Publication::source_id.eq("900000001"))
        .first()
        .await?
        .expect("stored publication"))
}

#[derive(Debug, db::FromRow)]
struct RawPublication {
    raw_text: String,
    raw_payload: String,
    case_number: Option<String>,
    source_url: Option<String>,
    source_hash: Option<String>,
    sealed_content: Option<String>,
}

async fn raw_row(id: i64) -> laravel::Result<RawPublication> {
    let row: Option<RawPublication> = db::query!(
        "SELECT raw_text, raw_payload::text AS raw_payload, case_number, source_url, source_hash, sealed_content FROM publications WHERE id = {id}"
    )
    .select_one_as()
    .await?;
    Ok(row.expect("publication row"))
}

fn assert_encrypted(row: &RawPublication) {
    assert_eq!(row.raw_text, "");
    assert_eq!(row.raw_payload, "{}");
    assert!(row.case_number.is_none());
    assert!(
        row.source_url.is_none() && row.source_hash.is_none(),
        "the link and hash lead back to the case"
    );
    let ciphertext = row.sealed_content.as_deref().expect("ciphertext stored");
    assert!(!ciphertext.contains(TEXT_FRAGMENT) && !ciphertext.contains("1000123"));
}

#[laravel::test]
async fn an_imported_publication_of_a_sealed_case_is_encrypted_at_rest(app: Application) -> laravel::Result<()> {
    let w = world(true).await?;
    import_for_firm(&FakePublicationSource::new(items()), w.firm_id, &plan()).await?;

    let publication = stored(w.firm_id).await?;
    assert_eq!(
        publication.legal_case_id,
        Some(w.case.id),
        "matched through the blind index"
    );
    assert_encrypted(&raw_row(publication.id).await?);
    let content = publication.content().expect("readable");
    assert!(content.raw_text.contains(TEXT_FRAGMENT));
    assert_eq!(content.case_number.as_deref(), Some(CASE_NUMBER));
    assert!(content.source_url.is_some() && content.source_hash.is_some());

    // Members and partners read it; a lawyer outside the allow-list gets 404 and never sees it listed.
    let page = app
        .get(format!("/erp/juridico/publicacoes/{}", publication.id))
        .acting_as(&w.admin)
        .await;
    page.assert_ok();
    assert!(page.text().contains(CASE_NUMBER));
    app.get(format!("/erp/juridico/publicacoes/{}", publication.id))
        .acting_as(&w.outsider)
        .await
        .assert_not_found();
    let listing = app
        .get("/erp/juridico/publicacoes?status=all")
        .acting_as(&w.outsider)
        .await;
    assert!(!listing.text().contains(CASE_NUMBER));

    assert_later_change_stays_encrypted(w.firm_id).await
}

/// A later change keeps the content and its revision encrypted.
async fn assert_later_change_stays_encrypted(firm_id: i64) -> laravel::Result<()> {
    let mut updated = items();
    updated[0] = serde_json::from_str(CANCELLED).expect("fixture");
    import_for_firm(&FakePublicationSource::new(updated), firm_id, &plan()).await?;
    let publication = stored(firm_id).await?;
    assert!(!publication.source_active);
    assert!(publication.sealed_content.is_some());
    assert_eq!(raw_row(publication.id).await?.raw_payload, "{}");
    let revision = PublicationRevision::query()
        .filter(PublicationRevision::publication_id.eq(publication.id))
        .first()
        .await?
        .expect("revision");
    assert_eq!(revision.raw_payload, serde_json::json!({}));
    assert!(revision.sealed_payload.is_some());
    assert!(
        revision.payload().expect("readable")["texto"]
            .as_str()
            .is_some_and(|t| t.contains(TEXT_FRAGMENT))
    );

    Ok(())
}

#[laravel::test]
async fn sealing_and_unsealing_a_case_encrypts_and_restores_its_publications(_: Application) -> laravel::Result<()> {
    let w = world(false).await?;
    import_for_firm(&FakePublicationSource::new(items()), w.firm_id, &plan()).await?;
    let publication = stored(w.firm_id).await?;
    assert!(publication.sealed_content.is_none());
    assert!(publication.raw_text.contains(TEXT_FRAGMENT));

    let mut case = w.case;
    case.seal(w.admin.id).await?;
    assert_encrypted(&raw_row(publication.id).await?);

    case.unseal().await?;
    let row = raw_row(publication.id).await?;
    assert!(row.sealed_content.is_none());
    assert!(row.raw_text.contains(TEXT_FRAGMENT));
    assert_eq!(row.case_number.as_deref(), Some(CASE_NUMBER));

    Ok(())
}

#[laravel::test]
async fn linking_a_publication_to_a_sealed_case_encrypts_it(app: Application) -> laravel::Result<()> {
    let w = world(true).await?;
    let publication = create!(Publication::factory() {
        firm_id: w.firm_id,
        raw_text: "<p>Intimação sigilosa de teste.</p>",
        case_number: Some("0001234-32.2023.5.02.0001".to_string()),
    })
    .await?;

    app.post(format!("/erp/juridico/publicacoes/{}/processo", publication.id))
        .acting_as(&w.admin)
        .form([("legal_case_id", w.case.id.to_string())])
        .await
        .assert_redirect();

    let row = raw_row(publication.id).await?;
    assert_eq!(row.raw_text, "");
    assert!(row.case_number.is_none());
    assert!(row.sealed_content.as_deref().is_some_and(|c| !c.contains("sigilosa")));
    let publication = stored_by_id(publication.id).await?;
    assert!(publication.content().expect("readable").raw_text.contains("sigilosa"));

    Ok(())
}

async fn stored_by_id(id: i64) -> laravel::Result<Publication> {
    Ok(Publication::query()
        .filter(Publication::id.eq(id))
        .first()
        .await?
        .expect("publication"))
}

/// The source sends the same publication every day, so a text that no key opens comes back by itself (#519). A changed
/// one keeps the lost content as a revision, because it may still be recovered.
#[laravel::test]
async fn the_next_import_writes_a_lost_text_again(app: Application) -> laravel::Result<()> {
    let w = world(true).await?;
    import_for_firm(&FakePublicationSource::new(items()), w.firm_id, &plan()).await?;
    let id = stored(w.firm_id).await?.id;
    let lost = lose("publications", "sealed_content", id).await?;

    let page = app
        .get(format!("/erp/juridico/publicacoes/{id}"))
        .acting_as(&w.admin)
        .await;
    page.assert_ok();
    import_for_firm(&FakePublicationSource::new(items()), w.firm_id, &plan()).await?;

    let publication = stored(w.firm_id).await?;
    let content = publication.content().expect("readable again");
    assert!(content.raw_text.contains(TEXT_FRAGMENT));
    assert_encrypted(&raw_row(id).await?);
    assert_ne!(raw_row(id).await?.sealed_content, Some(lost));
    Ok(())
}
