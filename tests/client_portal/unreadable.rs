//! What the client reads in the place of a text that no key opens (#519): never the words for the office.

use super::document_releases::{Given, NAME, given, public_id};
use super::*;
use crate::common::encrypted::{PLACEHOLDER, assert_opens, lose, stored};
use laravel::db;

const NEUTRAL: &str = "Texto indisponível no momento. Fale com o escritório.";

#[laravel::test]
async fn the_case_of_the_client_opens_with_a_neutral_text(app: Application) -> laravel::Result<()> {
    let g = given(&app).await?;
    let document = g.released(&app).await?;
    let release = db::query!("SELECT id FROM portal_document_releases WHERE vault_document_id = {document}")
        .scalar::<i64>()
        .await?
        .expect("release");
    let requirement = request_document(&app, &g.admin, &g.legal_case).await?;
    lose("portal_document_releases", "name_encrypted", release).await?;
    lose("document_requirements", "label_encrypted", requirement).await?;

    let page = app
        .get(format!("/portal/processos/{}", g.legal_case.id))
        .with_cookies_from(&g.login)
        .await;
    page.assert_ok();
    let text = page.text();
    assert!(text.contains(NEUTRAL) && !text.contains(PLACEHOLDER), "{text}");

    // The file itself is healthy: it only gets a plain name.
    let file = g.download(&app, &public_id(document).await?).await;
    file.assert_ok();
    let name = file.header("content-disposition").expect("header").to_owned();
    assert!(name.contains("documento.pdf") && !name.contains(NAME), "{name}");
    assert_opens(&app, &g.admin, &g.case_path(), "Ação Indenizatória").await;
    a_blank_name_keeps_the_lost_one(&app, &g, requirement).await
}

/// The office edits the kind of the document and leaves the empty name alone.
async fn a_blank_name_keeps_the_lost_one(app: &Application, g: &Given, id: i64) -> laravel::Result<()> {
    let lost = stored("document_requirements", "label_encrypted", id).await?;
    let person = g.legal_case.contact_id;
    let save = async |label: &str| {
        app.put(format!(
            "/erp/juridico/processos/{}/documentos-exigidos/{id}",
            g.legal_case.id
        ))
        .acting_as(&g.admin)
        .header("accept", "application/json")
        .json(json!({ "label": label, "expected_kind": "outro", "contact_id": person }))
        .await
    };
    save("").await.assert_redirect();
    assert_eq!(stored("document_requirements", "label_encrypted", id).await?, lost);
    save(PLACEHOLDER).await.assert_status(422);
    save("Comprovante de renda").await.assert_redirect();
    save("").await.assert_status(422);
    Ok(())
}

/// The office sees an empty field with a hint. Saving the panel without a new text keeps the stored one.
#[laravel::test]
async fn the_panel_of_the_portal_keeps_a_lost_status(app: Application) -> laravel::Result<()> {
    let g = given(&app).await?;
    let panel = format!("{}/portal", g.case_path());
    let save = async |text: &str| {
        app.put(&panel)
            .acting_as(&g.admin)
            .header("accept", "application/json")
            .json(json!({ "portal_enabled": true, "portal_status_summary": text }))
            .await
    };
    save("Aguardando a sentença").await.assert_redirect();
    let column = "portal_status_summary_encrypted";
    let kept = lose("legal_cases", column, g.legal_case.id).await?;
    app.get(g.case_path()).acting_as(&g.admin).await.assert_ok();
    save("").await.assert_redirect();
    assert_eq!(stored("legal_cases", column, g.legal_case.id).await?, Some(kept));
    save(PLACEHOLDER).await.assert_status(422);
    Ok(())
}
