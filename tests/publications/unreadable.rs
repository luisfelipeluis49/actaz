//! One publication of a sealed case whose text no key opens (#519): the inbox, Início and the page stay, and nobody
//! counts a deadline from a court that cannot be read.

use super::*;
use crate::common::encrypted::{PLACEHOLDER, assert_opens, lose, stored};

const INBOX: &str = "/erp/juridico/publicacoes";

/// The matched publication belongs to a sealed case, and its content is lost.
async fn lost_publication(w: &mut World) -> laravel::Result<String> {
    w.case_a.seal(w.admin_a.id).await?;
    lose("publications", "sealed_content", w.matched_a.id).await
}

#[laravel::test]
async fn the_inbox_and_the_first_page_keep_every_publication(app: Application) -> laravel::Result<()> {
    let mut w = world().await?;
    let kept = lost_publication(&mut w).await?;

    assert_opens(&app, &w.admin_a, INBOX, "0001234-32.2023.5.02.0001").await;
    app.get("/erp").acting_as(&w.admin_a).await.assert_ok();
    let page = app.get(path(&w.matched_a)).acting_as(&w.admin_a).await;
    page.assert_ok()
        .assert_inertia()
        .equals("publication.text", PLACEHOLDER)
        .equals("publication.case_number", PLACEHOLDER);
    let after = stored("publications", "sealed_content", w.matched_a.id).await?;
    assert_eq!(after, Some(kept));
    Ok(())
}

#[laravel::test]
async fn no_deadline_is_counted_from_a_court_that_cannot_be_read(app: Application) -> laravel::Result<()> {
    let mut w = world().await?;
    lost_publication(&mut w).await?;
    let refused = app
        .post(format!("{}/prazos", path(&w.matched_a)))
        .acting_as(&w.admin_a)
        .header("accept", "application/json")
        .form(deadline_form())
        .await;
    refused.assert_status(422);
    assert_eq!(Deadline::query().count().await?, 0);
    Ok(())
}

/// Unsealing the case moves the readable text into plain columns. What nobody can read stays encrypted, byte for byte.
#[laravel::test]
async fn unsealing_the_case_keeps_the_bytes(_: Application) -> laravel::Result<()> {
    let mut w = world().await?;
    let kept = lost_publication(&mut w).await?;
    w.case_a.unseal().await?;
    let after = stored("publications", "sealed_content", w.matched_a.id).await?;
    assert_eq!(after, Some(kept));
    Ok(())
}
