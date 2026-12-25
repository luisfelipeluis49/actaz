//! The number of a court reaches the browser while the database refuses every write (#457, ADR 0079). The session is
//! in the database, as in production, so saving it after the handler fails too.

use std::sync::Arc;

use app::config::filesystems::VAULT_DISK;
use app::services::court_filing::{
    AutomatedFilerSource, BoxFuture, ChannelCapabilitySource, CourtFiler, CourtFilerError, FilingRequest,
    FilingSubmissionResult, PJE_MNI_CHANNEL, parse_mni_datetime,
};
use laravel::db;
use laravel::storage;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::after_second_review::fixture_with_a1;
use super::review_round2::AllMniReadyCaps;
use super::{minimal_pdf, prepare_confirmed_package};

const NUMBER: &str = "PROT-NOT-SAVED-7";

/// The court accepts the petition, and from then on nothing can be written any more.
struct OutageDuringTheAnswer;

impl CourtFiler for OutageDuringTheAnswer {
    fn channel(&self) -> &'static str {
        PJE_MNI_CHANNEL
    }

    fn submit<'a>(
        &'a self,
        _request: &'a FilingRequest,
    ) -> BoxFuture<'a, Result<FilingSubmissionResult, CourtFilerError>> {
        Box::pin(async move {
            refuse_every_write().await.expect("the rest of this test cannot write");
            Ok(FilingSubmissionResult {
                protocol_number: NUMBER.to_owned(),
                filed_at: parse_mni_datetime("20260115235000").expect("date"),
                receipt_bytes: minimal_pdf(),
                receipt_mime: "application/pdf".to_owned(),
                external_reference: None,
                evidence_screenshots: Vec::new(),
            })
        })
    }
}

/// Every write of every table fails, as on a server with a full disk. A read-only transaction does not work in a test:
/// it ends with the savepoint of its statement, and its error makes the framework open a new connection.
async fn refuse_every_write() -> laravel::Result<()> {
    db::query!(
        "CREATE FUNCTION test_refuse_write() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'the disk is full' USING ERRCODE = '53100';
         END $$"
    )
    .statement()
    .await?;
    db::query!(
        "DO $$
         DECLARE name text;
         BEGIN
             FOR name IN SELECT tablename FROM pg_tables WHERE schemaname = current_schema() LOOP
                 EXECUTE format('CREATE TRIGGER test_refuse_write BEFORE INSERT OR UPDATE OR DELETE ON %I
                                 FOR EACH STATEMENT EXECUTE FUNCTION test_refuse_write()', name);
             END LOOP;
         END $$"
    )
    .statement()
    .await?;
    let write = db::query!("DELETE FROM sessions").delete().await;
    assert!(write.is_err(), "the outage must be real");
    Ok(())
}

struct CourtInAnOutage;

impl AutomatedFilerSource for CourtInAnOutage {
    fn pje_mni(&self, _actor_id: i64, _credential_id: i64) -> Arc<dyn CourtFiler> {
        Arc::new(OutageDuringTheAnswer)
    }
}

fn app_with_sessions_in_the_database() -> Application {
    app::testing::configure()
        .with_env("SESSION_DRIVER", "database")
        .create()
}

async fn send_during_an_outage(app: &Application) -> laravel::Result<(i64, TestResponse)> {
    let (fx, a1) = fixture_with_a1().await?;
    let pkg = prepare_confirmed_package(&fx, &fx.lawyer, "Number not saved").await?;
    app.swap_as(Arc::new(AllMniReadyCaps) as Arc<dyn ChannelCapabilitySource>);
    app.swap_as(Arc::new(CourtInAnOutage) as Arc<dyn AutomatedFilerSource>);
    let version = crate::common::inertia::asset_version(app).await;
    let response = app
        .post(format!("/erp/juridico/peticionamento/{}/protocolar-bot", pkg.id))
        .acting_as(&fx.lawyer)
        .header("x-inertia", "true")
        .header("x-inertia-version", version)
        .json(json!({ "channel": "pje_mni", "credential_id": a1.id, "revision": pkg.revision }))
        .await;
    Ok((pkg.id, response))
}

fn assert_page_has_the_number(package_id: i64, response: &TestResponse) -> laravel::Result<Value> {
    response.assert_ok();
    assert_eq!(response.header("x-inertia"), Some("true"));
    assert_eq!(response.header("cache-control"), Some("private, no-store"));
    let page: Value = serde_json::from_str(&response.text())?;
    assert_eq!(page["component"], "Erp/Law/FilingPackages/AnswerNotSaved");
    assert_eq!(page["encryptHistory"], true, "a shared computer keeps no readable copy");
    assert_eq!(
        page["url"],
        format!("/erp/juridico/peticionamento/{package_id}"),
        "loading the page again must not send anything"
    );
    let props = &page["props"];
    assert_eq!(props["protocol_number"], NUMBER);
    assert_eq!(props["court_filed_at"], "2026-01-16T02:50:00Z");
    assert_eq!(props["accepted"], true);
    assert_eq!(props["may_have_been_sent"], true);
    assert_eq!(props["package_id"], package_id);
    assert!(props.get("auth").is_none(), "no shared props: they need the database");
    Ok(page)
}

#[laravel::test(app = app_with_sessions_in_the_database)]
async fn the_number_reaches_the_browser_while_nothing_can_be_written(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(VAULT_DISK)?;
    let (package_id, response) = send_during_an_outage(&app).await?;
    let page = assert_page_has_the_number(package_id, &response)?;
    assert_eq!(page["props"]["kept_on_disk"], true);
    Ok(())
}

#[laravel::test(app = app_with_sessions_in_the_database)]
async fn the_number_reaches_the_browser_when_the_disk_fails_too(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(VAULT_DISK)?;
    // A file where the directory of the waiting answers belongs, so nothing can be written there.
    storage::disk(VAULT_DISK)?.put("court-filing", "x").await?;
    let (package_id, response) = send_during_an_outage(&app).await?;
    let page = assert_page_has_the_number(package_id, &response)?;
    assert_eq!(page["props"]["kept_on_disk"], false);
    Ok(())
}
