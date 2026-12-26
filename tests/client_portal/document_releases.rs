//! A document of the firm reaches exactly the client it was released to, and only while the release stands (#519).

use app::models::{Contact, Firm, LegalCase, PortalAuditLog, User, VaultDocument};
use app::services::agent_runtime::load_cases_told_on_whatsapp;
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::vault::{self, NewDocument};
use app::services::{ged, portal};
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::model::create;
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::{invite_contact, login_portal, release_case, request_document, setup_fixture, upload_file};
use crate::common::members::member_with_permissions;

const TITLE: &str = "Petição (estratégia interna)";
pub(super) const NAME: &str = "Petição inicial";
const PDF: &[u8] = b"%PDF-1.4\npeticao\n%%EOF\n";

pub(super) struct Given {
    pub(super) firm: Firm,
    pub(super) admin: User,
    pub(super) contact: Contact,
    pub(super) legal_case: LegalCase,
    pub(super) login: TestResponse,
    pub(super) mail: MailFake,
}

/// A client signed in to the portal, with a case that is on.
pub(super) async fn given(app: &Application) -> laravel::Result<Given> {
    let (firm, admin, _, _, _, contact, legal_case) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    invite_contact(app, &admin, &contact).await;
    let login = login_portal(app, &mail, "ana@cliente.com.br").await;
    release_case(app, &admin, legal_case.id, true).await.assert_redirect();
    Ok(Given {
        firm,
        admin,
        contact,
        legal_case,
        login,
        mail,
    })
}

impl Given {
    pub(super) async fn store(&self, case_id: Option<i64>) -> laravel::Result<i64> {
        let document = NewDocument {
            title: TITLE,
            kind: "other",
            legal_case_id: case_id,
            contact_id: None,
            uploaded_by_id: Some(self.admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        };
        Ok(Box::pin(vault::store_bytes(self.firm.id, document, PDF.to_vec()))
            .await?
            .id)
    }

    pub(super) fn case_path(&self) -> String {
        format!("/erp/juridico/cases/{}", self.legal_case.id)
    }

    /// Releases the version the document has now.
    pub(super) async fn release_as(&self, app: &Application, document_id: i64, name: &str) -> TestResponse {
        let version = VaultDocument::find_or_fail(document_id)
            .await
            .expect("document")
            .current_version_number;
        self.release_version(app, (document_id, version), name).await
    }

    pub(super) async fn release_version(
        &self,
        app: &Application,
        (document_id, version): (i64, i32),
        name: &str,
    ) -> TestResponse {
        app.post(format!("{}/portal/documentos", self.case_path()))
            .acting_as(&self.admin)
            .json(json!({ "vault_document_id": document_id, "version_number": version, "name": name }))
            .await
    }

    /// A newer version of a document, uploaded by the firm.
    pub(super) async fn add_version(&self, document_id: i64, bytes: Vec<u8>) -> laravel::Result<()> {
        let revision = VaultDocument::find_or_fail(document_id).await?.revision;
        Box::pin(ged::upload_new_version(
            self.firm.id,
            document_id,
            self.admin.id,
            revision,
            bytes,
            None,
        ))
        .await?;
        Ok(())
    }

    /// Stores a document of the case and releases it.
    pub(super) async fn released(&self, app: &Application) -> laravel::Result<i64> {
        let document_id = self.store(Some(self.legal_case.id)).await?;
        self.release_as(app, document_id, NAME)
            .await
            .assert_redirect_to(self.case_path());
        Ok(document_id)
    }

    pub(super) async fn withdraw(&self, app: &Application, document_id: i64) -> laravel::Result<()> {
        let id = db::query!("SELECT id FROM portal_document_releases WHERE vault_document_id = {document_id}")
            .scalar::<i64>()
            .await?
            .expect("release");
        app.delete(format!("{}/portal/documentos/{id}", self.case_path()))
            .acting_as(&self.admin)
            .await
            .assert_redirect();
        Ok(())
    }

    /// The documents on the client's page of the case, or `None` when they cannot open it.
    pub(super) async fn listed(&self, app: &Application) -> Option<Vec<Value>> {
        let page = app
            .get(format!("/portal/processos/{}", self.legal_case.id))
            .with_cookies_from(&self.login)
            .await;
        if page.status().as_u16() != 200 {
            page.assert_status(404);
            return None;
        }
        page.assert_inertia().prop("documents")?.as_array().cloned()
    }

    pub(super) async fn download(&self, app: &Application, public_id: &str) -> TestResponse {
        download(app, &self.login, public_id).await
    }

    pub(super) async fn save_case(&self, app: &Application, changes: Value) {
        let mut body = json!({
            "case_type": "judicial",
            "status": "active",
            "title": "Ação Indenizatória",
            "contact_id": self.contact.id,
        });
        for (key, value) in changes.as_object().expect("object") {
            body[key] = value.clone();
        }
        app.put(self.case_path())
            .acting_as(&self.admin)
            .json(body)
            .await
            .assert_redirect();
    }
}

async fn download(app: &Application, login: &TestResponse, public_id: &str) -> TestResponse {
    app.get(format!("/portal/arquivos/{public_id}/download"))
        .with_cookies_from(login)
        .await
}

pub(super) async fn public_id(document_id: i64) -> laravel::Result<String> {
    Ok(
        db::query!("SELECT public_id FROM portal_document_releases WHERE vault_document_id = {document_id}")
            .scalar::<String>()
            .await?
            .expect("release"),
    )
}

pub(super) async fn is_released(document_id: i64) -> laravel::Result<bool> {
    let releases = db::query!("SELECT count(*) FROM portal_document_releases WHERE vault_document_id = {document_id}")
        .scalar::<i64>()
        .await?;
    Ok(releases == Some(1))
}

#[laravel::test]
async fn the_client_downloads_what_was_released_under_its_own_name(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let first = g.released(&app).await?;
    let second = g.store(Some(g.legal_case.id)).await?;
    assert_eq!(
        g.listed(&app).await.expect("open").len(),
        1,
        "nothing goes out by itself"
    );
    g.release_as(&app, second, "Contrato").await.assert_redirect();

    let listed = g.listed(&app).await.expect("open");
    let names: Vec<_> = listed.iter().map(|file| file["name"].as_str().unwrap_or("")).collect();
    assert_eq!(names, ["Contrato", NAME], "newest first");
    let page = app
        .get(format!("/portal/processos/{}", g.legal_case.id))
        .with_cookies_from(&g.login)
        .await;
    assert!(!page.text().contains("estratégia interna"));

    let id = public_id(first).await?;
    let file = g.download(&app, &id).await;
    file.assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_header("x-content-type-options", "nosniff")
        .assert_download("Petição inicial.pdf");
    assert_eq!(file.bytes().as_ref(), PDF);
    Ok(())
}

#[laravel::test]
async fn staff_see_the_release_and_the_logs_never_name_the_document(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    let id = public_id(document_id).await?;
    g.download(&app, &id).await.assert_ok();
    g.download(&app, &id).await.assert_ok();

    let page = app.get(g.case_path()).acting_as(&g.admin).await;
    let page = page.assert_inertia();
    let release = page.prop("portal_releases.released.0").expect("release");
    assert_eq!(release["name"], NAME);
    assert_eq!(release["released_by"], json!(g.admin.name));
    assert!(release["released_at"].is_string() && release["first_downloaded_at"].is_string());
    assert_eq!(page.prop("portal_releases.options"), Some(&json!([])));

    g.withdraw(&app, document_id).await?;
    g.download(&app, &id).await.assert_status(404);
    assert_logs_without_a_name(&g, document_id).await
}

async fn assert_logs_without_a_name(g: &Given, document_id: i64) -> laravel::Result<()> {
    let logs = PortalAuditLog::query()
        .filter(PortalAuditLog::action.like("portal.document.%"))
        .order_by(PortalAuditLog::id.asc())
        .get()
        .await?;
    let actions: Vec<&str> = logs.iter().map(|log| log.action.as_str()).collect();
    let downloaded = "portal.document.downloaded";
    assert_eq!(
        actions,
        [
            "portal.document.released",
            downloaded,
            downloaded,
            "portal.document.withdrawn"
        ]
    );
    for log in &logs {
        assert_eq!(log.legal_case_id, Some(g.legal_case.id));
        assert_eq!(log.metadata["vault_document_id"], json!(document_id));
        let text = log.metadata.to_string();
        assert!(!text.contains("Petição"), "{text}");
    }
    assert_eq!(logs[0].actor_user_id, Some(g.admin.id));
    assert_history_without_a_name(g, document_id).await
}

async fn assert_history_without_a_name(g: &Given, document_id: i64) -> laravel::Result<()> {
    let history = db::query!(
        "SELECT action, metadata::text FROM activity_log
         WHERE firm_id = {g.firm.id} AND user_id = {g.admin.id} AND subject_type = 'VaultDocument'
           AND subject_id = {document_id} AND action LIKE 'vault_document.portal_%' ORDER BY id"
    )
    .select_as::<(String, String)>()
    .await?;
    let actions: Vec<&str> = history.iter().map(|(action, _)| action.as_str()).collect();
    assert_eq!(
        actions,
        ["vault_document.portal_released", "vault_document.portal_withdrawn"]
    );
    for (_, metadata) in &history {
        assert_eq!(
            serde_json::from_str::<Value>(metadata)?,
            json!({ "legal_case_id": g.legal_case.id })
        );
    }
    Ok(())
}

#[laravel::test]
async fn anybody_else_gets_the_same_404(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    let id = public_id(document_id).await?;
    let other = create!(Contact::factory() {
        firm_id: g.firm.id,
        name: "Bruno Outro Cliente",
        email: Some("bruno@cliente.com.br".to_string()),
    })
    .await?;
    invite_contact(&app, &g.admin, &other).await;
    let other_login = login_portal(&app, &g.mail, "bruno@cliente.com.br").await;
    download(&app, &other_login, &id).await.assert_status(404);

    let unknown = "0".repeat(32);
    for wrong in [document_id.to_string().as_str(), "x%27--", "%00", unknown.as_str()] {
        g.download(&app, wrong).await.assert_status(404);
    }
    let firm_b = Firm::query()
        .filter(Firm::slug.eq("escritorio-b"))
        .first_or_fail()
        .await?;
    let foreign = portal::find_released_document(firm_b.id, g.contact.id, &id).await;
    assert_eq!(foreign.err().map(|error| error.status().as_u16()), Some(404));

    app.get(format!("/portal/arquivos/{id}/download"))
        .await
        .assert_redirect_to("/portal/entrar");
    g.download(&app, &id).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_case_that_is_off_shows_nothing_until_it_is_on_again(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let id = public_id(g.released(&app).await?).await?;
    release_case(&app, &g.admin, g.legal_case.id, false)
        .await
        .assert_redirect();
    assert!(g.listed(&app).await.is_none());
    g.download(&app, &id).await.assert_status(404);
    release_case(&app, &g.admin, g.legal_case.id, true)
        .await
        .assert_redirect();
    g.download(&app, &id).await.assert_ok();
    Ok(())
}

/// The rule does not rely on the clean-up: a secret case shows nothing even if a release were left behind.
async fn upload_of_the_client(app: &Application, g: &Given) -> laravel::Result<i64> {
    let request = Box::pin(request_document(app, &g.admin, &g.legal_case)).await?;
    upload_file(app, &g.login, request).await.assert_redirect();
    let document = db::query!("SELECT vault_document_id FROM document_requirements WHERE id = {request}")
        .scalar::<i64>()
        .await?;
    Ok(document.expect("upload"))
}

#[laravel::test]
async fn only_an_unrestricted_document_of_this_case_can_be_released(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let case_id = g.legal_case.id;
    for level in ["confidencial", "sigiloso"] {
        let restricted = g.store(Some(case_id)).await?;
        db::query!("UPDATE vault_documents SET confidentiality_level = {level} WHERE id = {restricted}")
            .update()
            .await?;
        g.release_as(&app, restricted, NAME)
            .await
            .assert_invalid(&["vault_document_id"]);
    }
    let elsewhere = create!(LegalCase::factory() { firm_id: g.firm.id, contact_id: Some(g.contact.id) }).await?;
    let mut deleted = VaultDocument::find_or_fail(g.store(Some(case_id)).await?).await?;
    vault::soft_delete(g.admin.id, &mut deleted).await?;
    let from_the_client = Box::pin(upload_of_the_client(&app, &g)).await?;
    for document_id in [
        g.store(Some(elsewhere.id)).await?,
        g.store(None).await?,
        deleted.id,
        from_the_client,
    ] {
        g.release_as(&app, document_id, NAME).await.assert_status(404);
    }
    let own = g.store(Some(case_id)).await?;
    g.release_as(&app, own, "  ").await.assert_invalid(&["name"]);

    let page = app.get(g.case_path()).acting_as(&g.admin).await;
    let options = page.assert_inertia().prop("portal_releases.options").cloned();
    assert_eq!(
        options,
        Some(json!([{ "id": own, "title": TITLE, "title_unreadable": false, "version_number": 1 }]))
    );
    g.release_as(&app, own, NAME).await.assert_redirect();
    g.release_as(&app, own, NAME)
        .await
        .assert_invalid(&["vault_document_id"]);
    Ok(())
}

#[laravel::test]
async fn the_client_keeps_the_version_that_was_released(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    let newer = b"%PDF-1.4\ncom comentarios internos\n%%EOF\n".to_vec();
    g.add_version(document_id, newer.clone()).await?;
    let file = g.download(&app, &public_id(document_id).await?).await;
    assert_eq!(file.bytes().as_ref(), PDF);
    let page = app.get(g.case_path()).acting_as(&g.admin).await;
    let has_newer = page
        .assert_inertia()
        .prop("portal_releases.released.0.has_newer_version")
        .cloned();
    assert_eq!(has_newer, Some(json!(true)));

    g.withdraw(&app, document_id).await?;
    g.release_as(&app, document_id, NAME).await.assert_redirect();
    let file = g.download(&app, &public_id(document_id).await?).await;
    assert_eq!(file.bytes().as_ref(), newer.as_slice());
    Ok(())
}

#[laravel::test]
async fn the_name_in_the_header_is_safe(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.store(Some(g.legal_case.id)).await?;
    g.release_as(
        &app,
        document_id,
        "../../a\"; filename=\"x.exe\r\nSet-Cookie: a=b\u{202e}",
    )
    .await
    .assert_redirect();
    let file = g.download(&app, &public_id(document_id).await?).await;
    file.assert_ok();
    let header = file.header("content-disposition").expect("header").to_owned();
    assert!(header.starts_with("attachment;"), "{header}");
    assert!(header.ends_with(".pdf") || header.ends_with(".pdf\""), "{header}");
    assert!(!header.contains("..") && !header.contains('/'), "{header}");
    assert!(file.header("set-cookie").is_none_or(|cookie| !cookie.contains("a=b")));
    Ok(())
}

#[laravel::test]
async fn only_who_manages_the_portal_and_sees_the_vault_releases(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let g = Box::pin(given(&app)).await?;
    let document_id = g.store(Some(g.legal_case.id)).await?;
    let cases = ["law.cases.view", "law.cases.manage", "law.cases.all.view"];
    let without_portal = member_with_permissions(&g.firm, &[&cases[..], &["law.vault.view"]].concat()).await?;
    let without_vault = member_with_permissions(&g.firm, &[&cases[..], &["portal.gerir"]].concat()).await?;
    for member in [&without_portal, &without_vault] {
        app.post(format!("{}/portal/documentos", g.case_path()))
            .acting_as(member)
            .json(json!({ "vault_document_id": document_id, "version_number": 1, "name": NAME }))
            .await
            .assert_forbidden();
    }
    let page = app.get(g.case_path()).acting_as(&without_portal).await;
    assert_eq!(page.assert_inertia().prop("portal_releases"), Some(&Value::Null));
    let page = app.get(g.case_path()).acting_as(&without_vault).await;
    assert!(!page.text().contains("estratégia interna"));
    let can_see_vault = page.assert_inertia().prop("portal_releases.can_see_vault").cloned();
    assert_eq!(can_see_vault, Some(json!(false)));
    Ok(())
}

/// The assistant on WhatsApp reads the cases of a client and nothing about the files released at them.
#[laravel::test]
async fn the_assistant_learns_nothing_from_a_release(app: Application) -> laravel::Result<()> {
    let g = Box::pin(given(&app)).await?;
    let before = load_cases_told_on_whatsapp(g.legal_case.firm_id, g.contact.id).await?;
    g.released(&app).await?;
    let after = load_cases_told_on_whatsapp(g.legal_case.firm_id, g.contact.id).await?;
    assert_eq!(after.len(), 1);
    assert_eq!(format!("{before:?}"), format!("{after:?}"));
    Ok(())
}

#[laravel::test]
async fn the_copy_of_the_client_data_lists_what_was_released(app: Application) -> laravel::Result<()> {
    let g = Box::pin(given(&app)).await?;
    let document_id = g.released(&app).await?;
    // What is stored for the person counts, also while they cannot open it.
    for on in [true, false] {
        release_case(&app, &g.admin, g.legal_case.id, on)
            .await
            .assert_redirect();
        let package = build_contact_export_package(g.firm.id, g.contact.id).await?;
        let package = serde_json::to_value(&package)?;
        let documents = package["portal"]["documents"].as_array().expect("documents");
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0]["name"], NAME);
        assert_eq!(documents[0]["legal_case_id"], json!(g.legal_case.id));
        assert!(!package.to_string().contains(TITLE));
    }
    g.withdraw(&app, document_id).await?;
    let package = build_contact_export_package(g.firm.id, g.contact.id).await?;
    assert!(package.portal.documents.is_empty());
    Ok(())
}
