//! Who may release and take back, which version goes out, and what another firm's address gives (#519).

use app::models::{Contact, Firm, LegalCase, User};
use laravel::db;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::json;

use super::document_releases::{Given, NAME, given, is_released, public_id};
use crate::common::members::member_with_permissions;
use crate::common::second_connection::{commit, hold, own_pid, second, until_it_waits};

#[laravel::test]
async fn a_version_that_nobody_looked_at_is_not_released(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.store(Some(g.legal_case.id)).await?;
    let page = app.get(g.case_path()).acting_as(&g.admin).await;
    let shown = page
        .assert_inertia()
        .prop("portal_releases.options.0.version_number")
        .cloned();
    assert_eq!(shown, Some(json!(1)));
    g.add_version(document_id, b"%PDF-1.4\nminuta interna\n%%EOF\n".to_vec())
        .await?;

    let refused = g.release_version(&app, (document_id, 1), NAME).await;
    refused.assert_invalid(&["vault_document_id"]);
    assert!(refused.text().contains("Há uma versão mais nova deste documento"));
    assert!(!is_released(document_id).await?);
    app.assert_database_missing("mail_outbox", json!({ "category": "portal_news" }))
        .await;

    g.release_version(&app, (document_id, 2), NAME).await.assert_redirect();
    assert!(is_released(document_id).await?);
    Ok(())
}

async fn try_to_withdraw(app: &Application, g: &Given, user: &User, document_id: i64) -> laravel::Result<u16> {
    let id = db::query!("SELECT id FROM portal_document_releases WHERE vault_document_id = {document_id}")
        .scalar::<i64>()
        .await?
        .expect("release");
    let path = format!("{}/portal/documentos/{id}", g.case_path());
    let answer = app
        .delete(path)
        .acting_as(user)
        .header("accept", "application/json")
        .await;
    Ok(answer.status().as_u16())
}

#[laravel::test]
async fn only_who_manages_the_portal_of_this_case_takes_a_document_back(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let mut g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    let cases = ["law.cases.view", "law.cases.manage"];
    let all = "law.cases.all.view";
    let without_portal = member_with_permissions(&g.firm, &[&cases[..], &[all]].concat()).await?;
    let elsewhere = member_with_permissions(&g.firm, &[&cases[..], &["portal.gerir"]].concat()).await?;
    let manager = member_with_permissions(&g.firm, &[&cases[..], &["portal.gerir", all]].concat()).await?;
    update!(g.legal_case {
        responsible_user_id: Some(g.admin.id),
        confidentiality_level: "confidencial".to_owned(),
    })
    .await?;
    assert_eq!(try_to_withdraw(&app, &g, &without_portal, document_id).await?, 403);
    assert_eq!(try_to_withdraw(&app, &g, &elsewhere, document_id).await?, 404);
    assert!(is_released(document_id).await?);
    assert_eq!(try_to_withdraw(&app, &g, &manager, document_id).await?, 302);
    assert!(!is_released(document_id).await?);
    Ok(())
}

/// The session belongs to one firm, so the address of another firm asks for a login and never shows a file.
#[laravel::test]
async fn the_address_of_another_firm_serves_nothing(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let id = public_id(g.released(&app).await?).await?;
    for path in [
        format!("/portal/processos/{}", g.legal_case.id),
        format!("/portal/arquivos/{id}/download"),
    ] {
        app.get(&path)
            .header("host", "firm-b.test")
            .with_cookies_from(&g.login)
            .await
            .assert_redirect_to("/portal/entrar");
        app.get(&path).with_cookies_from(&g.login).await.assert_ok();
    }
    Ok(())
}

/// More documents with a version and a release, like a released one.
async fn copy_release(g: &Given, newest: i64, copies: i32) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO vault_documents
         SELECT (jsonb_populate_record(d, jsonb_build_object(
                    'id', nextval('vault_documents_id_seq'), 'storage_path', d.storage_path || '-' || n))).*
         FROM vault_documents d, generate_series(1, {copies}) n WHERE d.id = {newest}"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO vault_document_versions
         SELECT (jsonb_populate_record(v, jsonb_build_object('id', nextval('vault_document_versions_id_seq'),
                    'document_id', d.id, 'storage_path', v.storage_path || '-' || d.id))).*
         FROM vault_document_versions v JOIN vault_documents d ON d.legal_case_id = {g.legal_case.id} AND d.id > {newest}
         WHERE v.document_id = {newest}"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO portal_document_releases (firm_id, public_id, legal_case_id, contact_id, vault_document_id,
             version_number, name_encrypted, released_by_id, released_at)
         SELECT r.firm_id, md5(d.id::text), r.legal_case_id, r.contact_id, d.id, 1, r.name_encrypted,
                r.released_by_id, r.released_at
         FROM portal_document_releases r JOIN vault_documents d ON d.legal_case_id = r.legal_case_id AND d.id > {newest}
         WHERE r.vault_document_id = {newest}"
    )
    .insert()
    .await?;
    Ok(())
}

#[laravel::test]
async fn a_long_list_of_released_documents_hides_none_that_is_left(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let left = g.store(Some(g.legal_case.id)).await?;
    let newest = g.released(&app).await?;
    copy_release(&g, newest, 200).await?;
    let page = app.get(g.case_path()).acting_as(&g.admin).await;
    let page = page.assert_inertia();
    let released = page.prop("portal_releases.released").and_then(|list| list.as_array());
    assert_eq!(released.map(Vec::len), Some(201));
    let options = page.prop("portal_releases.options").and_then(|list| list.as_array());
    let options = options.expect("options");
    assert_eq!(options.len(), 1);
    assert_eq!(options[0]["id"], json!(left));
    Ok(())
}

/// Finance holds the firm and then wants the case. A release that waits for the firm must not hold the case already.
#[laravel::test]
async fn a_release_takes_the_firm_before_the_case(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.store(Some(g.legal_case.id)).await?;
    let pid = own_pid().await?;
    commit(db::default_connection()?).await?;
    hold("firms", g.firm.id).await?;
    let finance = async {
        until_it_waits(pid).await?;
        hold("legal_cases", g.legal_case.id).await?;
        commit(second()?).await
    };
    let (released, finance) = tokio::join!(g.release_as(&app, document_id, NAME), finance);
    finance?;
    released.assert_redirect();
    assert!(is_released(document_id).await?);
    Ok(())
}

/// A client of another firm, signed in at the address of their own firm, gets the uniform answer.
#[laravel::test]
async fn a_client_of_another_firm_gets_the_same_404(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let id = public_id(g.released(&app).await?).await?;
    let admin = User::query()
        .filter(User::email.eq("admin-b@escritoriob.com.br"))
        .first_or_fail()
        .await?;
    let firm = Firm::query()
        .filter(Firm::slug.eq("escritorio-b"))
        .first_or_fail()
        .await?;
    let email = "caio@cliente.com.br";
    let client = create!(Contact::factory() { firm_id: firm.id, email: Some(email.to_string()) }).await?;
    super::invite_contact(&app, &admin, &client).await;
    let host = "firm-b.test";
    app.post("/portal/entrar")
        .header("host", host)
        .form([("email", email)])
        .await;
    super::deliver_outbox().await?;
    let code = super::extract_otp_from_body(super::login_mail_bodies(&g.mail).last().expect("login mail"));
    let login = app
        .post("/portal/codigo")
        .header("host", host)
        .form([("email", email), ("code", code.as_str())])
        .await;
    let open = async |path: String| app.get(path).header("host", host).with_cookies_from(&login).await;
    open("/portal".to_owned()).await.assert_ok();
    open(format!("/portal/processos/{}", g.legal_case.id))
        .await
        .assert_status(404);
    open(format!("/portal/arquivos/{id}/download")).await.assert_status(404);
    Ok(())
}

/// The outbox refuses the e-mail after the release is saved: staff read that the client was not told, and no error page.
#[laravel::test]
async fn a_release_stands_when_its_notice_cannot_be_queued(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.store(Some(g.legal_case.id)).await?;
    db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    db::query!("ALTER TABLE mail_outbox ADD CONSTRAINT no_news CHECK (category <> 'portal_news') NOT VALID")
        .statement()
        .await?;
    let released = g.release_as(&app, document_id, NAME).await;
    released.assert_redirect_to(g.case_path());
    assert!(is_released(document_id).await?);
    let page = app
        .get(g.case_path())
        .acting_as(&g.admin)
        .with_cookies_from(&released)
        .await;
    let status = page.assert_inertia().prop("status").cloned().unwrap_or_default();
    let status = status.as_str().unwrap_or_default();
    assert!(
        status.contains("Documento liberado. O cliente ainda não foi avisado"),
        "{status:?}"
    );
    Ok(())
}

/// Turning the portal of a case on tells the client about what was released before, and staff read that.
#[laravel::test]
async fn staff_read_that_the_client_hears_of_earlier_releases(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let switch = async |on: bool| {
        let saved = super::release_case(&app, &g.admin, g.legal_case.id, on).await;
        saved.assert_redirect();
        let page = app
            .get(g.case_path())
            .acting_as(&g.admin)
            .with_cookies_from(&saved)
            .await;
        page.assert_inertia().prop("status").cloned().unwrap_or_default()
    };
    switch(false).await;
    g.released(&app).await?;
    let status = switch(true).await;
    let status = status.as_str().unwrap_or_default();
    assert!(
        status.contains("O aviso do que foi liberado vai por e-mail"),
        "{status:?}"
    );
    let again = switch(true).await;
    assert_eq!(again, json!("Configurações do Portal do Cliente atualizadas."));
    Ok(())
}

/// Somebody else's client in the same firm, for the uniform answer on the same address.
#[laravel::test]
async fn another_client_of_the_firm_cannot_open_the_case(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let id = public_id(g.released(&app).await?).await?;
    let other =
        create!(Contact::factory() { firm_id: g.firm.id, email: Some("bruno@cliente.com.br".to_string()) }).await?;
    create!(LegalCase::factory() { firm_id: g.firm.id, contact_id: Some(other.id) }).await?;
    super::invite_contact(&app, &g.admin, &other).await;
    let login = super::login_portal(&app, &g.mail, "bruno@cliente.com.br").await;
    for path in [
        format!("/portal/processos/{}", g.legal_case.id),
        format!("/portal/arquivos/{id}/download"),
    ] {
        app.get(path).with_cookies_from(&login).await.assert_status(404);
    }
    Ok(())
}
