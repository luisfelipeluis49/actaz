use app::models::contact_consent::{ConsentPurpose, ContactConsent};
use app::models::{Contact, DataSubjectRequest, LegalCase, Task, WhatsappMessage, WhatsappThread};
use app::services::lgpd_requests::{self, deletion};
use app::services::retention;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{LgpdFixture, setup_fixture};

async fn create_clean_lead_thread(f: &LgpdFixture) -> laravel::Result<Contact> {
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
    Ok(lead)
}

async fn erase_clean_lead(app: &Application, f: &LgpdFixture, lead: &Contact) -> laravel::Result<i64> {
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
    Ok(req.id)
}

async fn assert_erased_and_terminal(
    app: &Application,
    f: &LgpdFixture,
    lead: &Contact,
    req_id: i64,
) -> laravel::Result<()> {
    assert!(Contact::find(lead.id).await?.is_none());
    assert_eq!(
        WhatsappThread::query()
            .filter(WhatsappThread::firm_id.eq(f.firm_a.id) & WhatsappThread::contact_id.eq(Some(lead.id)))
            .count()
            .await?,
        0
    );

    let req_after = DataSubjectRequest::find_or_fail(req_id).await?;
    assert_eq!(req_after.status, "atendida");

    // Terminal deletion request cannot be decided again (422).
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", req_id))
        .acting_as(&f.admin_a2)
        .form([
            ("expected_revision", req_after.revision.to_string()),
            ("status", "atendida".to_string()),
        ])
        .await
        .assert_status(422);
    Ok(())
}

async fn create_open_case_client(f: &LgpdFixture) -> laravel::Result<Contact> {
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
    Ok(client)
}

async fn assert_partial_anonymization_with_reason(
    app: &Application,
    f: &LgpdFixture,
    client: &Contact,
) -> laravel::Result<()> {
    // 2. Contact with open case -> partial anonymization with required reason.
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
async fn deletion_clean_lead_and_open_case_sod_and_idempotency(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let lead = create_clean_lead_thread(&f).await?;
    let req_id = erase_clean_lead(&app, &f, &lead).await?;
    assert_erased_and_terminal(&app, &f, &lead, req_id).await?;

    let client = create_open_case_client(&f).await?;
    assert_partial_anonymization_with_reason(&app, &f, &client).await?;

    Ok(())
}

async fn correction_updates_contact(f: &LgpdFixture, contact: &Contact) -> laravel::Result<()> {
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
    Ok(())
}

async fn revoke_consent_and_mirror_optout(f: &LgpdFixture, contact: &Contact) -> laravel::Result<DataSubjectRequest> {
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
    Ok(rev_req)
}

async fn respond_rotate_and_expire(
    app: &Application,
    f: &LgpdFixture,
    rev_req: DataSubjectRequest,
) -> laravel::Result<()> {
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
async fn correction_consent_revocation_response_key_rotation_and_5yr_pseudonymization(
    app: Application,
) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Joao Antigo",
        email: Some("joao@exemplo.com.br".to_string()),
    })
    .await?;

    correction_updates_contact(&f, &contact).await?;
    let rev_req = revoke_consent_and_mirror_optout(&f, &contact).await?;
    respond_rotate_and_expire(&app, &f, rev_req).await?;

    Ok(())
}

async fn create_identity_pending_deletion(
    app: &Application,
    f: &LgpdFixture,
    contact: &Contact,
) -> laravel::Result<DataSubjectRequest> {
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

    lgpd_requests::verify_identity(f.firm_a.id, del_req.id, f.admin_a.id, del_req.revision, "E-mail").await
}

async fn refuse_self_close_and_backwards(app: &Application, f: &LgpdFixture, del_req: &DataSubjectRequest) {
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
}

async fn cancel_then_refuse_reopen(
    app: &Application,
    f: &LgpdFixture,
    del_req: &DataSubjectRequest,
) -> laravel::Result<()> {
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
async fn state_machine_blocks_terminal_reopening_and_deletion_bypass_via_status(
    app: Application,
) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Titular Estado",
        email: Some("estado@exemplo.com.br".to_string()),
    })
    .await?;

    let del_req = create_identity_pending_deletion(&app, &f, &contact).await?;
    refuse_self_close_and_backwards(&app, &f, &del_req).await;
    cancel_then_refuse_reopen(&app, &f, &del_req).await?;

    Ok(())
}

async fn client_with_case_and_newsletter(f: &LgpdFixture) -> laravel::Result<Contact> {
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
    Ok(client)
}

async fn stale_revision_keeps_consents(
    app: &Application,
    f: &LgpdFixture,
    client: &Contact,
    req: &DataSubjectRequest,
) -> laravel::Result<()> {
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
    Ok(())
}

async fn partial_anonymization_revokes(app: &Application, f: &LgpdFixture, req: &DataSubjectRequest) {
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
}

async fn assert_newsletter_consent_states(f: &LgpdFixture, client: &Contact) -> laravel::Result<()> {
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
async fn partial_anonymization_revokes_marketing_consents_and_stale_revision_is_atomic(
    app: Application,
) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let client = client_with_case_and_newsletter(&f).await?;

    let req = lgpd_requests::create_portal_request(f.firm_a.id, client.id, "eliminacao").await?;
    stale_revision_keeps_consents(&app, &f, &client, &req).await?;
    laravel::db::query!(
        "INSERT INTO mail_outbox
             (firm_id, contact_id, recipient_email_encrypted, subject_encrypted, body_encrypted, category)
         VALUES ({f.firm_a.id}, {client.id}, 'e', 's', 'b', 'portal_invitation')"
    )
    .insert()
    .await?;
    partial_anonymization_revokes(&app, &f, &req).await;
    app.assert_database_missing("mail_outbox", json!({ "contact_id": client.id }))
        .await;
    assert_newsletter_consent_states(&f, &client).await?;

    Ok(())
}
