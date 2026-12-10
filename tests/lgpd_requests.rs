use std::io::Read as _;

use app::jobs::GenerateLgpdExport;
use app::mail::PortalLoginCodeMail;
use app::models::contact_consent::{ConsentPurpose, ContactConsent};
use app::models::contact_interaction::ContactInteraction;
use app::models::court_credential::CourtCredential;
use app::models::{
    Contact, DataSubjectRequest, DataSubjectRequestEvent, Firm, FirmUser, LegalCase, Profile, Task, User,
    VaultDocument, WhatsappMessage, WhatsappThread,
};
use app::seeders;
use app::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender};
use app::services::lgpd_requests::{self, deletion, export, zip};
use app::services::portal;
use app::services::retention;
use flate2::read::DeflateDecoder;
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

struct LgpdFixture {
    firm_a: Firm,
    admin_a: User,
    admin_a2: User,
    collaborator: User,
    admin_b: User,
}

async fn setup_fixture(app: &Application) -> laravel::Result<LgpdFixture> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");

    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");

    let admin_a2 = create!(User::factory() {
        name: "Segunda Administradora",
        email: "admin2@gammarogoncalves.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: admin_a2.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let firm_b = create!(Firm::factory() {
        name: "Escritório B",
        slug: "escritorio-b",
    })
    .await?;
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin@escritoriob.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    Ok(LgpdFixture {
        firm_a,
        admin_a,
        admin_a2,
        collaborator,
        admin_b,
    })
}

fn find_zip_entry(zip_bytes: &[u8], filename: &str) -> Option<String> {
    let needle = filename.as_bytes();
    let mut pos = 0;
    while pos + 30 <= zip_bytes.len() {
        if &zip_bytes[pos..pos + 4] != b"PK\x03\x04" {
            break;
        }
        let comp_size = u32::from_le_bytes(zip_bytes[pos + 18..pos + 22].try_into().ok()?) as usize;
        let name_len = u16::from_le_bytes(zip_bytes[pos + 26..pos + 28].try_into().ok()?) as usize;
        let extra_len = u16::from_le_bytes(zip_bytes[pos + 28..pos + 30].try_into().ok()?) as usize;
        let name_start = pos + 30;
        let data_start = name_start + name_len + extra_len;
        let data_end = data_start + comp_size;
        if data_end > zip_bytes.len() {
            break;
        }
        if &zip_bytes[name_start..name_start + name_len] == needle {
            let mut decoder = DeflateDecoder::new(&zip_bytes[data_start..data_end]);
            let mut out = String::new();
            decoder.read_to_string(&mut out).ok()?;
            return Some(out);
        }
        pos = data_end;
    }
    None
}

#[laravel::test]
async fn staff_lifecycle_due_date_permissions_cross_firm_and_stale_guard(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Maria Silva",
        email: Some("maria@exemplo.com.br".to_string()),
    })
    .await?;

    // Collaborator without lgpd.gerir gets 403.
    app.get("/adm/lgpd").acting_as(&f.collaborator).await.assert_status(403);

    // Admin registers a request.
    let create_res = app
        .post("/adm/lgpd")
        .acting_as(&f.admin_a)
        .form([
            ("contact_id", contact.id.to_string()),
            ("request_type", "confirmacao".to_string()),
            ("channel", "manual".to_string()),
            ("received_on", "2026-12-01".to_string()),
            ("simplified_immediate", "1".to_string()),
        ])
        .await;
    create_res.assert_redirect();

    let req = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(f.firm_a.id))
        .first()
        .await?
        .expect("created request");
    assert_eq!(req.status, "identidade_pendente");
    assert_eq!(req.received_on.to_string(), "2026-12-01");
    assert_eq!(req.due_on.to_string(), "2026-12-16"); // 15 days per Art. 19 II
    assert!(req.simplified_replied_at.is_some());

    // Cross-firm 404.
    app.get(format!("/adm/lgpd/{}", req.id))
        .acting_as(&f.admin_b)
        .await
        .assert_status(404);

    // Stale-tab guard (409) when expected_revision mismatches.
    app.post(format!("/adm/lgpd/{}/verificar-identidade", req.id))
        .acting_as(&f.admin_a)
        .form([("expected_revision", "999"), ("method", "RG conferido")])
        .await
        .assert_status(409);

    // Verify identity succeeds and advances status.
    app.post(format!("/adm/lgpd/{}/verificar-identidade", req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", req.revision.to_string()),
            ("method", "RG conferido por videochamada".to_string()),
        ])
        .await
        .assert_redirect();

    let req = DataSubjectRequest::find_or_fail(req.id).await?;
    assert_eq!(req.status, "recebida");
    assert!(req.identity_verified_at.is_some());

    // Append-only history cannot be mutated.
    let err = db::query!("UPDATE data_subject_request_events SET event_type = 'tampered' WHERE request_id = {req.id}")
        .update()
        .await
        .unwrap_err();
    assert!(err.to_string().contains("append-only"));

    Ok(())
}

#[laravel::test]
async fn portal_request_requires_session_and_isolates_contacts(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let mail = mail::fake();
    let contact_a = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Ana Portal",
        email: Some("ana-portal@exemplo.com.br".to_string()),
    })
    .await?;
    let contact_b = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Outro Cliente",
        email: Some("outro-portal@exemplo.com.br".to_string()),
    })
    .await?;

    // Unauthenticated access redirects to /portal/entrar.
    app.get("/portal/meus-dados").await.assert_redirect_to("/portal/entrar");

    // Invite and log in contact_a.
    portal::invite_contact(&f.firm_a, &contact_a, f.admin_a.id, None, None).await?;
    app.post("/portal/entrar")
        .form([("email", "ana-portal@exemplo.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    let sent = mail.sent::<PortalLoginCodeMail>();
    let magic_token = sent[0]
        .mailable()
        .magic_url
        .split("token=")
        .nth(1)
        .expect("token")
        .to_string();
    let login_res = app.get(format!("/portal/magic?token={magic_token}")).await;
    login_res.assert_redirect_to("/portal");

    // Portal page renders.
    app.get("/portal/meus-dados")
        .with_cookies_from(&login_res)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store");

    // Disallowed type for portal (confirmacao) -> 422.
    app.post("/portal/meus-dados")
        .with_cookies_from(&login_res)
        .form([("request_type", "confirmacao")])
        .await
        .assert_status(422);

    // Allowed type (acesso) creates request for contact_a in 'recebida' status.
    app.post("/portal/meus-dados")
        .with_cookies_from(&login_res)
        .form([("request_type", "acesso")])
        .await
        .assert_redirect_to("/portal/meus-dados");

    let req_a = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(f.firm_a.id) & DataSubjectRequest::contact_id.eq(Some(contact_a.id)))
        .first()
        .await?
        .expect("portal request");
    assert_eq!(req_a.channel, "client_portal");
    assert_eq!(req_a.status, "recebida");

    // Create a portal request for contact_b and verify contact_a gets 404 when trying to download it.
    let req_b = lgpd_requests::create_portal_request(f.firm_a.id, contact_b.id, "portabilidade").await?;
    app.get(format!("/portal/meus-dados/{}/download", req_b.id))
        .with_cookies_from(&login_res)
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test]
async fn export_package_excludes_sealed_credentials_and_expires_after_7_days(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Carlos Export",
        email: Some("carlos@exemplo.com.br".to_string()),
        phone: Some("11988887777".to_string()),
        contact_type: "client",
    })
    .await?;
    let other_contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Sigiloso Outro",
        email: Some("outro-cliente@exemplo.com.br".to_string()),
    })
    .await?;

    // Non-sealed case (included) & sealed case (excluded).
    let public_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        title: "Ação de Cobrança Pública",
    })
    .await?;
    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        title: "Segredo Absoluto Família",
    })
    .await?;
    sealed_case.seal(f.admin_a.id).await?;

    // Court credential (must never appear in export).
    create!(CourtCredential {
        firm_id: f.firm_a.id,
        holder_user_id: Some(f.admin_a.id),
        portal_name: "TJSP",
        login: "SUPER_SECRET_LOGIN_TOKEN".to_string(),
        password: "SUPER_SECRET_PASSWORD".to_string(),
        notes: Some("Nota privilegiada interna".to_string()),
    })
    .await?;

    // Interaction + WhatsApp + Capture.
    create!(ContactInteraction {
        firm_id: f.firm_a.id,
        contact_id: contact.id,
        author_user_id: Some(f.admin_a.id),
        channel: Some("manual".to_string()),
        entry_point: Some("staff".to_string()),
        kind: "email".to_string(),
        direction: "entrada".to_string(),
        occurred_at: laravel::now().timestamp(),
        administrative: false,
        summary: Some("Contato solicitou cópia de dados.".to_string()),
    })
    .await?;

    let thread = create!(WhatsappThread {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        phone_hash: "hash-carlos-1".to_string(),
        phone_encrypted: "5511988887777".to_string(),
    })
    .await?;
    create!(WhatsappMessage {
        firm_id: f.firm_a.id,
        thread_id: thread.id,
        contact_id: Some(contact.id),
        direction: "inbound".to_string(),
        message_type: "text".to_string(),
        sender_kind: "contact".to_string(),
        body_encrypted: "Olá, gostaria dos meus dados.".to_string(),
        event_timestamp: laravel::now().timestamp(),
        delivery_status: "received".to_string(),
    })
    .await?;

    Box::pin(channel_capture::capture(
        f.firm_a.id,
        CaptureChannel::Manual,
        CaptureSender {
            contact_id: Some(contact.id),
            name: Some(contact.name.clone()),
            email: contact.email.clone(),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("manual".to_string()),
            external_id: Some("lgpd-export-test-1".to_string()),
            subject: Some("Atendimento inicial".to_string()),
            ..Default::default()
        },
    ))
    .await?;

    // Portal request + enqueue export.
    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "portabilidade").await?;
    let fake_queue = queue::fake();
    let req = lgpd_requests::enqueue_export(f.firm_a.id, req.id, f.admin_a.id, req.revision).await?;
    assert_eq!(req.export_status.as_deref(), Some("pending"));
    assert_eq!(fake_queue.pushed::<GenerateLgpdExport>().len(), 1);

    // Atomic & idempotent job execution.
    Box::pin(export::process_export_job(f.firm_a.id, req.id)).await?;
    Box::pin(export::process_export_job(f.firm_a.id, req.id)).await?;

    let req = DataSubjectRequest::find_or_fail(req.id).await?;
    assert_eq!(req.export_status.as_deref(), Some("ready"));
    let doc_id = req.export_vault_document_id.expect("vault doc");
    assert_eq!(
        VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(f.firm_a.id) & VaultDocument::contact_id.eq(Some(contact.id)))
            .count()
            .await?,
        1
    );

    // Download via staff endpoint and inspect ZIP contents.
    let download_res = app
        .get(format!("/adm/lgpd/{}/exportar/download", req.id))
        .acting_as(&f.admin_a)
        .await;
    download_res.assert_ok();
    download_res.assert_header("content-type", "application/zip");
    download_res.assert_header("cache-control", "private, no-store");
    let zip_bytes = lgpd_requests::download_export(f.firm_a.id, req.id, "staff", Some(f.admin_a.id)).await?;
    assert!(zip_bytes.starts_with(b"PK\x03\x04"));

    let json_text = find_zip_entry(&zip_bytes, "dados-titular.json").expect("dados-titular.json");
    let summary_text = find_zip_entry(&zip_bytes, "resumo-titular.txt").expect("resumo-titular.txt");

    assert!(json_text.contains("Carlos Export"));
    assert!(json_text.contains(&public_case.title));
    assert!(json_text.contains("Olá, gostaria dos meus dados."));
    assert!(summary_text.contains("RELATÓRIO DE DADOS PESSOAIS"));

    // Exclusions check!
    assert!(!json_text.contains("Segredo Absoluto Família"));
    assert!(!json_text.contains("SUPER_SECRET_LOGIN_TOKEN"));
    assert!(!json_text.contains("SUPER_SECRET_PASSWORD"));
    assert!(!json_text.contains(&other_contact.name));

    // Download was logged.
    assert!(
        DataSubjectRequestEvent::query()
            .filter(
                DataSubjectRequestEvent::request_id.eq(req.id)
                    & DataSubjectRequestEvent::event_type.eq("export_downloaded")
            )
            .exists()
            .await?
    );

    // Advance 8 days -> export link expired (410), and purge_expired erases Vault document.
    app.travel(8.days());
    app.get(format!("/adm/lgpd/{}/exportar/download", req.id))
        .acting_as(&f.admin_a)
        .await
        .assert_status(410);

    lgpd_requests::purge_expired(retention::today()?).await?;
    let erased_doc = VaultDocument::find_or_fail(doc_id).await?;
    assert!(erased_doc.erased_at.is_some());

    Ok(())
}

#[laravel::test]
async fn export_excludes_confidential_cases_and_obligations_linked_to_hidden_cases(
    app: Application,
) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Helena Export",
        email: Some("helena@exemplo.com.br".to_string()),
        contact_type: "client",
    })
    .await?;
    let normal = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        title: "Caso Normal Visivel",
    })
    .await?;
    let confidential = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        title: "Caso Confidencial Oculto",
    })
    .await?;
    let sealed = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        title: "Caso Sigiloso Oculto",
    })
    .await?;
    let confidential_id = confidential.id;
    db::query!("UPDATE legal_cases SET confidentiality_level = 'confidencial' WHERE id = {confidential_id}")
        .update()
        .await?;
    let mut sealed = sealed;
    sealed.seal(f.admin_a.id).await?;

    for (case_id, title) in [
        (None, "Obrigacao Avulsa Visivel"),
        (Some(normal.id), "Obrigacao Caso Normal Visivel"),
        (Some(confidential.id), "Obrigacao Caso Confidencial Oculta"),
        (Some(sealed.id), "Obrigacao Caso Sigiloso Oculta"),
    ] {
        let firm_id = f.firm_a.id;
        let contact_id = contact.id;
        let encrypted = laravel::crypt::encrypt_string(title)?;
        db::query!(
            "INSERT INTO document_obligations (firm_id, kind, title_encrypted, legal_case_id, contact_id, due_on, series_start_on)
             VALUES ({firm_id}, 'validade_procuracao', {encrypted}, {case_id}, {contact_id}, '2027-01-10', '2027-01-10')"
        )
        .update()
        .await?;
    }

    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "portabilidade").await?;
    let _queue = queue::fake();
    let req = lgpd_requests::enqueue_export(f.firm_a.id, req.id, f.admin_a.id, req.revision).await?;
    Box::pin(export::process_export_job(f.firm_a.id, req.id)).await?;
    let zip_bytes = lgpd_requests::download_export(f.firm_a.id, req.id, "staff", Some(f.admin_a.id)).await?;
    let json_text = find_zip_entry(&zip_bytes, "dados-titular.json").expect("dados-titular.json");

    assert!(json_text.contains("Caso Normal Visivel"));
    assert!(json_text.contains("Obrigacao Avulsa Visivel"));
    assert!(json_text.contains("Obrigacao Caso Normal Visivel"));
    assert!(!json_text.contains("Caso Confidencial Oculto"));
    assert!(!json_text.contains("Caso Sigiloso Oculto"));
    assert!(!json_text.contains("Obrigacao Caso Confidencial Oculta"));
    assert!(!json_text.contains("Obrigacao Caso Sigiloso Oculta"));

    Ok(())
}

#[laravel::test]
async fn deletion_clean_lead_and_open_case_sod_and_idempotency(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;

    // 1. Clean lead: delete removes everything + SoD blocks requester from deciding.
    let lead = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Lead Limpo",
        email: Some("lead-limpo@exemplo.com.br".to_string()),
    })
    .await?;
    let thread = create!(WhatsappThread {
        firm_id: f.firm_a.id,
        contact_id: Some(lead.id),
        phone_hash: "hash-lead-limpo".to_string(),
        phone_encrypted: "5511977776666".to_string(),
    })
    .await?;
    create!(WhatsappMessage {
        firm_id: f.firm_a.id,
        thread_id: thread.id,
        contact_id: Some(lead.id),
        direction: "inbound".to_string(),
        message_type: "text".to_string(),
        sender_kind: "contact".to_string(),
        body_encrypted: "Oi".to_string(),
        event_timestamp: laravel::now().timestamp(),
        delivery_status: "received".to_string(),
    })
    .await?;

    let req =
        lgpd_requests::create_staff_request(f.firm_a.id, lead.id, "eliminacao", "manual", None, false, f.admin_a.id)
            .await?;
    let req = lgpd_requests::verify_identity(f.firm_a.id, req.id, f.admin_a.id, req.revision, "E-mail").await?;

    // SoD: admin_a (creator) gets 403 when trying to decide deletion.
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", req.revision.to_string()),
            ("status", "atendida".to_string()),
        ])
        .await
        .assert_status(403);

    // admin_a2 executes deletion -> full erasure.
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", req.id))
        .acting_as(&f.admin_a2)
        .form([
            ("expected_revision", req.revision.to_string()),
            ("status", "atendida".to_string()),
        ])
        .await
        .assert_redirect();

    assert!(Contact::find(lead.id).await?.is_none());
    assert_eq!(
        WhatsappThread::query()
            .filter(WhatsappThread::firm_id.eq(f.firm_a.id) & WhatsappThread::contact_id.eq(Some(lead.id)))
            .count()
            .await?,
        0
    );

    let req_after = DataSubjectRequest::find_or_fail(req.id).await?;
    assert_eq!(req_after.status, "atendida");

    // Terminal deletion request cannot be decided again (422).
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", req.id))
        .acting_as(&f.admin_a2)
        .form([
            ("expected_revision", req_after.revision.to_string()),
            ("status", "atendida".to_string()),
        ])
        .await
        .assert_status(422);

    // 2. Contact with open case -> partial anonymization with required reason.
    let client = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Cliente Processo Aberto",
        email: Some("cliente-aberto@exemplo.com.br".to_string()),
        contact_type: "client",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(client.id),
        title: "Processo Ativo",
        status: "active",
    })
    .await?;

    let preview = deletion::preview_deletion_decision(f.firm_a.id, client.id).await?;
    assert!(!preview.can_erase_completely);
    assert!(preview.requires_partial_anonymization);

    let req2 = lgpd_requests::create_portal_request(f.firm_a.id, client.id, "eliminacao").await?;

    // Missing reason -> 422.
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", req2.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", req2.revision.to_string()),
            ("status", "atendida".to_string()),
            ("reason", "".to_string()),
        ])
        .await
        .assert_status(422);

    // With reason -> negada_parcial, contact preserved for open case.
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", req2.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", req2.revision.to_string()),
            ("status", "atendida".to_string()),
            ("reason", "Processo judicial ativo (LGPD art. 7º, VI).".to_string()),
        ])
        .await
        .assert_redirect();

    let req2_after = DataSubjectRequest::find_or_fail(req2.id).await?;
    assert_eq!(req2_after.status, "negada_parcial");
    assert!(Contact::find(client.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn correction_consent_revocation_response_key_rotation_and_5yr_pseudonymization(
    app: Application,
) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Joao Antigo",
        email: Some("joao@exemplo.com.br".to_string()),
    })
    .await?;

    // Correction creates task and updates contact.
    let corr_req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "correcao").await?;
    let corr_req = lgpd_requests::record_correction(
        f.firm_a.id,
        corr_req.id,
        f.admin_a.id,
        corr_req.revision,
        Some("João Corrigido"),
        None,
        None,
        "Acentuação corrigida",
    )
    .await?;
    assert_eq!(corr_req.status, "atendida");
    let task_id = corr_req.correction_task_id.expect("correction task");
    assert!(Task::find(task_id).await?.is_some());
    assert_eq!(Contact::find_or_fail(contact.id).await?.name, "João Corrigido");

    // Consent revocation revokes newsletter and mirrors WhatsApp opt-out.
    create!(ContactConsent {
        firm_id: f.firm_a.id,
        contact_id: contact.id,
        purpose: ConsentPurpose::Newsletter.key(),
        status: "active",
        authorized_address: "joao@exemplo.com.br",
        text_version: "v1",
        text_hash: "h1",
        recorded_at: laravel::now().timestamp(),
        channel: "website_form",
    })
    .await?;
    let wt = create!(WhatsappThread {
        firm_id: f.firm_a.id,
        contact_id: Some(contact.id),
        phone_hash: "hash-joao-rev".to_string(),
        phone_encrypted: "5511966665555".to_string(),
    })
    .await?;
    let rev_req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "revogacao_consentimento").await?;
    let rev_req =
        lgpd_requests::execute_consent_revocation(f.firm_a.id, rev_req.id, f.admin_a.id, rev_req.revision).await?;
    assert_eq!(rev_req.status, "atendida");
    assert!(WhatsappThread::find_or_fail(wt.id).await?.opted_out_at.is_some());

    // Response sent to portal inbox.
    let rev_req = lgpd_requests::send_response(
        f.firm_a.id,
        rev_req.id,
        f.admin_a.id,
        rev_req.revision,
        "Consentimentos revogados conforme solicitado.",
    )
    .await?;
    assert_eq!(rev_req.response_channel.as_deref(), Some("portal"));

    // Key rotation succeeds cleanly.
    let _rotated = lgpd_requests::rotate_encrypted_fields().await?;

    // 5-year retention pseudonymizes old requests and clears event summaries.
    app.travel((5 * 365 + 10).days());
    let pseudonymized = lgpd_requests::purge_expired(retention::today()?).await?;
    assert!(pseudonymized >= 2);
    let after = DataSubjectRequest::find_or_fail(rev_req.id).await?;
    assert!(after.pseudonymized_at.is_some());
    assert!(after.contact_id.is_none());
    assert!(after.response_text_encrypted.is_none());

    Ok(())
}

#[laravel::test]
async fn state_machine_blocks_terminal_reopening_and_deletion_bypass_via_status(
    app: Application,
) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Titular Estado",
        email: Some("estado@exemplo.com.br".to_string()),
    })
    .await?;

    let del_req = lgpd_requests::create_staff_request(
        f.firm_a.id,
        contact.id,
        "eliminacao",
        "manual",
        None,
        false,
        f.admin_a.id,
    )
    .await?;

    // Deletion cannot be decided while identidade_pendente (422).
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", del_req.id))
        .acting_as(&f.admin_a2)
        .form([
            ("expected_revision", del_req.revision.to_string()),
            ("status", "atendida".to_string()),
        ])
        .await
        .assert_status(422);

    let del_req =
        lgpd_requests::verify_identity(f.firm_a.id, del_req.id, f.admin_a.id, del_req.revision, "E-mail").await?;

    // Requester cannot close their own deletion request via /status (422).
    app.post(format!("/adm/lgpd/{}/status", del_req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", del_req.revision.to_string()),
            ("status", "atendida".to_string()),
        ])
        .await
        .assert_status(422);

    // Cannot transition back to identidade_pendente (422).
    app.post(format!("/adm/lgpd/{}/status", del_req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", del_req.revision.to_string()),
            ("status", "identidade_pendente".to_string()),
        ])
        .await
        .assert_status(422);

    // Cancel request (terminal) -> cannot be reopened via /status (422).
    app.post(format!("/adm/lgpd/{}/status", del_req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", del_req.revision.to_string()),
            ("status", "cancelada".to_string()),
        ])
        .await
        .assert_redirect();

    let cancelled = DataSubjectRequest::find_or_fail(del_req.id).await?;
    assert_eq!(cancelled.status, "cancelada");

    app.post(format!("/adm/lgpd/{}/status", del_req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", cancelled.revision.to_string()),
            ("status", "em_analise".to_string()),
        ])
        .await
        .assert_status(422);

    Ok(())
}

#[laravel::test]
async fn portal_intake_dedupes_open_requests_and_enforces_hourly_cap(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let mail = mail::fake();
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Portal Cap",
        email: Some("portal-cap@exemplo.com.br".to_string()),
    })
    .await?;

    portal::invite_contact(&f.firm_a, &contact, f.admin_a.id, None, None).await?;
    app.post("/portal/entrar")
        .form([("email", "portal-cap@exemplo.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    let sent = mail.sent::<PortalLoginCodeMail>();
    let magic_token = sent[0]
        .mailable()
        .magic_url
        .split("token=")
        .nth(1)
        .expect("token")
        .to_string();
    let login_res = app.get(format!("/portal/magic?token={magic_token}")).await;
    login_res.assert_redirect_to("/portal");

    // Loop POST of the same type: 1st succeeds, 2nd returns 409 (duplicate open request).
    app.post("/portal/meus-dados")
        .with_cookies_from(&login_res)
        .form([("request_type", "acesso")])
        .await
        .assert_redirect_to("/portal/meus-dados");
    app.post("/portal/meus-dados")
        .with_cookies_from(&login_res)
        .form([("request_type", "acesso")])
        .await
        .assert_status(409);

    // Create 4 more requests of distinct types (total 5 in the last hour).
    for req_type in ["portabilidade", "correcao", "eliminacao", "revogacao_consentimento"] {
        app.post("/portal/meus-dados")
            .with_cookies_from(&login_res)
            .form([("request_type", req_type)])
            .await
            .assert_redirect_to("/portal/meus-dados");
    }

    // Close the 'acesso' request so it's no longer open, then POST 'acesso' again -> hits 5/hour cap (429).
    let open_acesso = DataSubjectRequest::query()
        .filter(
            DataSubjectRequest::firm_id.eq(f.firm_a.id)
                & DataSubjectRequest::contact_id.eq(Some(contact.id))
                & DataSubjectRequest::request_type.eq("acesso"),
        )
        .first()
        .await?
        .expect("acesso request");
    lgpd_requests::update_status(
        f.firm_a.id,
        open_acesso.id,
        f.admin_a.id,
        open_acesso.revision,
        "cancelada",
        None,
    )
    .await?;

    app.post("/portal/meus-dados")
        .with_cookies_from(&login_res)
        .form([("request_type", "acesso")])
        .await
        .assert_status(429);

    Ok(())
}

#[laravel::test]
async fn partial_anonymization_revokes_marketing_consents_and_stale_revision_is_atomic(
    app: Application,
) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let client = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Cliente Consentimentos",
        email: Some("consent-parcial@exemplo.com.br".to_string()),
        contact_type: "client",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: Some(client.id),
        title: "Ação em Curso",
        status: "active",
    })
    .await?;
    create!(ContactConsent {
        firm_id: f.firm_a.id,
        contact_id: client.id,
        purpose: ConsentPurpose::Newsletter.key(),
        status: "active",
        authorized_address: "consent-parcial@exemplo.com.br",
        text_version: "v1",
        text_hash: "h1",
        recorded_at: laravel::now().timestamp(),
        channel: "website_form",
    })
    .await?;

    let req = lgpd_requests::create_portal_request(f.firm_a.id, client.id, "eliminacao").await?;

    // Stale revision -> 409, contact untouched and no revocation consent rows committed.
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", "999".to_string()),
            ("status", "atendida".to_string()),
            ("reason", "Processo em curso.".to_string()),
        ])
        .await
        .assert_status(409);

    assert_eq!(
        ContactConsent::query()
            .filter(
                ContactConsent::firm_id.eq(f.firm_a.id)
                    & ContactConsent::contact_id.eq(client.id)
                    & ContactConsent::status.eq("revoked")
            )
            .count()
            .await?,
        0
    );

    // Valid revision -> partial anonymization revokes newsletter while preserving original active grant proof.
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", req.revision.to_string()),
            ("status", "atendida".to_string()),
            ("reason", "Processo em curso (art. 7º, VI).".to_string()),
        ])
        .await
        .assert_redirect();

    assert_eq!(
        ContactConsent::query()
            .filter(
                ContactConsent::firm_id.eq(f.firm_a.id)
                    & ContactConsent::contact_id.eq(client.id)
                    & ContactConsent::purpose.eq(ConsentPurpose::Newsletter.key())
                    & ContactConsent::status.eq("active")
            )
            .count()
            .await?,
        1
    );
    assert_eq!(
        ContactConsent::query()
            .filter(
                ContactConsent::firm_id.eq(f.firm_a.id)
                    & ContactConsent::contact_id.eq(client.id)
                    & ContactConsent::purpose.eq(ConsentPurpose::Newsletter.key())
                    & ContactConsent::status.eq("revoked")
            )
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test]
async fn export_rejects_terminal_and_processing_and_tombstones_previous_doc(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let mail = mail::fake();
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Export Double",
        email: Some("export-double@exemplo.com.br".to_string()),
    })
    .await?;

    portal::invite_contact(&f.firm_a, &contact, f.admin_a.id, None, None).await?;
    app.post("/portal/entrar")
        .form([("email", "export-double@exemplo.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    let sent = mail.sent::<PortalLoginCodeMail>();
    let magic_token = sent[0]
        .mailable()
        .magic_url
        .split("token=")
        .nth(1)
        .expect("token")
        .to_string();
    let login_res = app.get(format!("/portal/magic?token={magic_token}")).await;
    login_res.assert_redirect_to("/portal");

    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "acesso").await?;
    let _queue = queue::fake();

    // Simulate in-flight 'processing' state -> enqueue_export returns 409.
    db::query!("UPDATE data_subject_requests SET export_status = 'processing' WHERE id = {req.id}")
        .update()
        .await?;
    app.post(format!("/adm/lgpd/{}/exportar", req.id))
        .acting_as(&f.admin_a)
        .form([("expected_revision", req.revision.to_string())])
        .await
        .assert_status(409);

    // Reset to failed, enqueue and run export #1.
    db::query!("UPDATE data_subject_requests SET export_status = 'failed' WHERE id = {req.id}")
        .update()
        .await?;
    let req = lgpd_requests::enqueue_export(f.firm_a.id, req.id, f.admin_a.id, req.revision).await?;
    Box::pin(export::process_export_job(f.firm_a.id, req.id)).await?;
    let req = DataSubjectRequest::find_or_fail(req.id).await?;
    let first_doc_id = req.export_vault_document_id.expect("first export doc");

    // Portal download carries cache-control: private, no-store.
    app.get(format!("/portal/meus-dados/{}/download", req.id))
        .with_cookies_from(&login_res)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store");

    // Re-enqueuing after 'ready' tombstones the previous Vault document!
    let req = lgpd_requests::enqueue_export(f.firm_a.id, req.id, f.admin_a.id, req.revision).await?;
    assert!(req.export_vault_document_id.is_none());
    assert!(VaultDocument::find_or_fail(first_doc_id).await?.erased_at.is_some());

    // Terminal request rejects enqueue_export (422).
    let req = lgpd_requests::update_status(f.firm_a.id, req.id, f.admin_a.id, req.revision, "cancelada", None).await?;
    app.post(format!("/adm/lgpd/{}/exportar", req.id))
        .acting_as(&f.admin_a)
        .form([("expected_revision", req.revision.to_string())])
        .await
        .assert_status(422);

    Ok(())
}

#[laravel::test]
async fn pseudonymization_cutoff_boundary_and_zip_validation_and_terminal_guards(
    app: Application,
) -> laravel::Result<()> {
    // ZIP entry name validation.
    assert!(zip::build_zip(&[("", b"x")]).is_err());
    assert!(zip::build_zip(&[("../evil.txt", b"x")]).is_err());
    assert!(zip::build_zip(&[("a/b.txt", b"x")]).is_err());
    assert!(zip::build_zip(&[(r"a\b.txt", b"x")]).is_err());

    let f = setup_fixture(&app).await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Boundary Titular",
        email: Some("boundary@exemplo.com.br".to_string()),
    })
    .await?;

    // Terminal guards on record_correction and execute_consent_revocation.
    let corr = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "correcao").await?;
    let corr =
        lgpd_requests::update_status(f.firm_a.id, corr.id, f.admin_a.id, corr.revision, "cancelada", None).await?;
    assert!(
        lgpd_requests::record_correction(
            f.firm_a.id,
            corr.id,
            f.admin_a.id,
            corr.revision,
            Some("X"),
            None,
            None,
            ""
        )
        .await
        .is_err()
    );

    let rev = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "revogacao_consentimento").await?;
    let rev = lgpd_requests::update_status(f.firm_a.id, rev.id, f.admin_a.id, rev.revision, "cancelada", None).await?;
    assert!(
        lgpd_requests::execute_consent_revocation(f.firm_a.id, rev.id, f.admin_a.id, rev.revision)
            .await
            .is_err()
    );

    // Pseudonymization boundary using (created_at AT TIME ZONE 'America/Sao_Paulo')::date < cutoff:
    // Set created_at on `corr` to 2020-01-10 02:00 UTC (2020-01-09 23:00 America/Sao_Paulo)
    // and on `rev` to 2020-01-10 04:00 UTC (2020-01-10 01:00 America/Sao_Paulo).
    // With today = 2025-01-10, cutoff is 2020-01-10, so `corr` (2020-01-09 SP) IS pseudonymized
    // and `rev` (2020-01-10 SP) is NOT pseudonymized.
    db::query!("UPDATE data_subject_requests SET created_at = '2020-01-10T02:00:00Z' WHERE id = {corr.id}")
        .update()
        .await?;
    db::query!("UPDATE data_subject_requests SET created_at = '2020-01-10T04:00:00Z' WHERE id = {rev.id}")
        .update()
        .await?;

    // A request that is still open is never pseudonymized, however old.
    let open = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "portabilidade").await?;
    assert_eq!(open.status, "recebida");
    db::query!("UPDATE data_subject_requests SET created_at = '2019-01-01T12:00:00Z' WHERE id = {open.id}")
        .update()
        .await?;

    let today: laravel::time::civil::Date = "2025-01-10".parse().expect("date");
    let count = lgpd_requests::purge_expired(today).await?;
    assert_eq!(count, 1);
    assert!(
        DataSubjectRequest::find_or_fail(open.id)
            .await?
            .pseudonymized_at
            .is_none()
    );
    assert!(
        DataSubjectRequest::find_or_fail(corr.id)
            .await?
            .pseudonymized_at
            .is_some()
    );
    assert!(
        DataSubjectRequest::find_or_fail(rev.id)
            .await?
            .pseudonymized_at
            .is_none()
    );

    Ok(())
}
