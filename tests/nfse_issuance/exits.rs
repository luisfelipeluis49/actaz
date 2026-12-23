//! Final ways out of an unfinished attempt: discard, administrator's closing, and what each one still
//! allows for the invoice (#459, table in ADR 0086 §5).

use std::sync::Arc;

use app::models::User;
use app::services::invoicing;
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::nfse::{
    self, FakeNfseProvider, NfseDocumentSummary, NfseTransportError, install_test_provider_for_firm,
};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;

use super::hardening::insert_stale_doc;
use super::lifecycle_and_http::{
    NfseFixture, confirm_from_preview, current_confirmation, seeded_firm_and_admin,
    setup_sao_paulo_simples_firm_and_emitted_invoice,
};
use super::recheck_high::create_non_admin_member;
use super::recheck2_fixes::enable_prod;

pub(super) const REASON: &str = "Conferido no portal, nenhuma nota desta fatura.";

/// A production firm whose provider is the fake one for as long as the guard lives.
pub(super) async fn production_firm() -> laravel::Result<(NfseFixture, FakeNfseProvider, nfse::ProviderOverrideGuard)> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    Ok((fx, fake, guard))
}

/// The last request, or the draft that never became one, is five minutes old.
pub(super) async fn five_minutes_later(invoice_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE nfse_documents SET updated_at = updated_at - interval '5 minutes',
                last_request_at = last_request_at - interval '5 minutes'
         WHERE invoice_id = {invoice_id}"
    )
    .update()
    .await?;
    Ok(())
}

pub(super) async fn issue(fx: &NfseFixture, fake: &FakeNfseProvider) -> laravel::Result<NfseDocumentSummary> {
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, fake).await
}

pub(super) async fn look_up(fx: &NfseFixture) -> laravel::Result<NfseDocumentSummary> {
    nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await
}

pub(super) async fn current(fx: &NfseFixture) -> laravel::Result<NfseDocumentSummary> {
    let mut documents = nfse::latest_documents_by_invoice(fx.firm.id).await?;
    Ok(documents.remove(&fx.invoice_id).expect("document"))
}

/// A request that left, and a clear "not found" after the wait.
pub(super) async fn sent_and_not_found(
    fx: &NfseFixture,
    fake: &FakeNfseProvider,
) -> laravel::Result<NfseDocumentSummary> {
    fake.push_emit(Err(NfseTransportError::Timeout));
    issue(fx, fake).await?;
    five_minutes_later(fx.invoice_id).await?;
    look_up(fx).await
}

pub(super) async fn post(
    app: &Application,
    fx: &NfseFixture,
    user: &User,
    action: &str,
    body: serde_json::Value,
) -> TestResponse {
    app.post(format!("/erp/financeiro/faturamento/{}/nfse/{action}", fx.invoice_id))
        .acting_as(user)
        .json(body)
        .await
}

pub(super) async fn finance_colleague(firm_id: i64) -> laravel::Result<User> {
    let user = create_non_admin_member(firm_id).await?;
    db::query!(
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT m.profile_id, p.id FROM firm_user m, permissions p
         WHERE m.firm_id = {firm_id} AND m.user_id = {user.id} AND p.key IN ('finance.view', 'finance.manage')
         ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;
    Ok(user)
}

pub(super) async fn logged(doc_id: i64, action: &str) -> laravel::Result<Vec<serde_json::Value>> {
    let rows = db::query!(
        "SELECT metadata FROM activity_log
         WHERE subject_type = 'nfse_document' AND subject_id = {doc_id} AND action = {action}"
    )
    .select_as::<(serde_json::Value,)>()
    .await?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}

pub(super) async fn issue_is_refused(fx: &NfseFixture, fake: &FakeNfseProvider, why: &str) -> laravel::Result<()> {
    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert!(!preview.can_issue);
    assert!(
        preview.blocking_issues.iter().any(|issue| issue.contains(why)),
        "{:?}",
        preview.blocking_issues
    );
    let confirm = confirm_from_preview(&preview);
    let sent = fake.recorded_emits().len();
    let refused = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, fake).await;
    assert!(refused.is_err());
    assert_eq!(fake.recorded_emits().len(), sent);
    Ok(())
}

#[laravel::test]
async fn a_draft_that_was_never_sent_is_discarded_and_the_invoice_is_free(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm().await?;
    insert_stale_doc(fx.firm.id, fx.invoice_id, "producao", "preparada", 7, "DPS-DRAFT-7").await?;
    let draft = current(&fx).await?;
    let body = json!({ "document_id": draft.id });
    let (_, stranger) = seeded_firm_and_admin().await?;
    post(&app, &fx, &stranger, "descarte", body.clone())
        .await
        .assert_status(404);
    let outsider = create_non_admin_member(fx.firm.id).await?;
    post(&app, &fx, &outsider, "descarte", body.clone())
        .await
        .assert_status(403);

    let colleague = finance_colleague(fx.firm.id).await?;
    post(&app, &fx, &colleague, "descarte", body.clone())
        .await
        .assert_redirect();
    assert_eq!(current(&fx).await?.status, "descartada");
    let entries = logged(draft.id, "finance.nfse.discarded").await?;
    assert_eq!(
        entries,
        [json!({ "invoice_id": fx.invoice_id, "nfse_document_id": draft.id })]
    );
    post(&app, &fx, &colleague, "descarte", body).await.assert_status(422);

    let issued = issue(&fx, &fake).await?;
    assert_eq!(issued.status, "autorizada");
    assert_ne!(issued.id, draft.id);
    Ok(())
}

#[laravel::test]
async fn an_attempt_that_may_still_be_sending_is_never_discarded(app: Application) -> laravel::Result<()> {
    let (fx, _fake, _guard) = production_firm().await?;
    insert_stale_doc(fx.firm.id, fx.invoice_id, "producao", "preparada", 8, "DPS-LIVE-8").await?;
    let doc = current(&fx).await?;
    for (status, seconds) in [("preparada", 0), ("enviando", 300), ("incerta", 300)] {
        db::query!(
            "UPDATE nfse_documents SET status = {status}, updated_at = NOW() - make_interval(secs => {seconds}::int)
             WHERE id = {doc.id}"
        )
        .update()
        .await?;
        let refused = post(&app, &fx, &fx.admin, "descarte", json!({ "document_id": doc.id })).await;
        refused.assert_invalid(&["nfse"]);
        assert_eq!(current(&fx).await?.status, status);
    }
    Ok(())
}

#[laravel::test]
async fn closing_needs_an_administrator_a_reason_and_a_check_on_the_portal(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm().await?;
    let doc = sent_and_not_found(&fx, &fake).await?;
    assert_eq!((doc.status.as_str(), doc.not_found_confirmed), ("nao_localizada", true));
    let body = json!({ "document_id": doc.id, "reason_text": REASON, "confirm_no_note": true });
    let (_, stranger) = seeded_firm_and_admin().await?;
    let colleague = finance_colleague(fx.firm.id).await?;
    for (user, status) in [(&stranger, 404), (&colleague, 403)] {
        post(&app, &fx, user, "encerramento", body.clone())
            .await
            .assert_status(status);
    }
    let unchecked = json!({ "document_id": doc.id, "reason_text": REASON });
    post(&app, &fx, &fx.admin, "encerramento", unchecked)
        .await
        .assert_invalid(&["confirm_no_note"]);
    let explained = "Informe uma justificativa entre 15 e 255 caracteres.";
    for reason in ["", "curta"] {
        let refused = json!({ "document_id": doc.id, "reason_text": reason, "confirm_no_note": true });
        post(&app, &fx, &fx.admin, "encerramento", refused)
            .await
            .assert_status(422)
            .assert_json_path("errors.reason_text.0", explained);
    }
    assert_eq!(current(&fx).await?.status, "nao_localizada");

    post(&app, &fx, &fx.admin, "encerramento", body).await.assert_redirect();
    assert_eq!(current(&fx).await?.status, "encerrada_sem_nota");
    assert_reason_is_private(&fx, doc.id).await?;
    issue_is_refused(&fx, &fake, "o ActaZ não emite outra NFS-e").await
}

/// Encrypted in the row, absent from the activity log, and part of the client's LGPD export.
async fn assert_reason_is_private(fx: &NfseFixture, doc_id: i64) -> laravel::Result<()> {
    let stored = db::query!("SELECT cancellation_reason_encrypted FROM nfse_documents WHERE id = {doc_id}")
        .scalar::<String>()
        .await?
        .expect("reason");
    assert!(!stored.contains("portal"));
    let entries = logged(doc_id, "finance.nfse.closed_without_note").await?;
    assert_eq!(
        entries,
        [json!({ "invoice_id": fx.invoice_id, "nfse_document_id": doc_id })]
    );
    let contact_id = db::query!("SELECT client_contact_id FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?
        .expect("client");
    let package = build_contact_export_package(fx.firm.id, contact_id).await?;
    assert_eq!(package.nfse_documents[0].ending_reason.as_deref(), Some(REASON));
    Ok(())
}

#[laravel::test]
async fn a_closed_attempt_allows_a_manual_note_or_the_cancellation(_app: Application) -> laravel::Result<()> {
    for registers in [true, false] {
        let (fx, fake, _guard) = production_firm().await?;
        let doc = sent_and_not_found(&fx, &fake).await?;
        let (firm_id, invoice_id) = (fx.firm.id, fx.invoice_id);
        let blocked = invoicing::cancel(firm_id, invoice_id, "Fatura em duplicidade", fx.admin.id).await;
        assert!(blocked.is_err());
        let attempt = nfse::AttemptRef {
            firm_id,
            invoice_id,
            document_id: doc.id,
        };
        nfse::close_attempt(&fx.firm, attempt, REASON, true, &fx.admin).await?;
        if registers {
            let (number, date) = (Some("PORTAL-5"), Some("2026-12-22"));
            invoicing::update_nsfe(firm_id, invoice_id, number, date, None, fx.admin.id).await?;
        } else {
            invoicing::cancel(firm_id, invoice_id, "Fatura em duplicidade", fx.admin.id).await?;
        }
    }
    Ok(())
}

/// The result is unknown as long as no clear lookup came after the wait.
#[laravel::test]
async fn an_attempt_with_an_unknown_result_is_never_closed(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm().await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    let doc = issue(&fx, &fake).await?;
    let body = json!({ "document_id": doc.id, "reason_text": REASON, "confirm_no_note": true });
    let close = async || post(&app, &fx, &fx.admin, "encerramento", body.clone()).await;
    close().await.assert_invalid(&["nfse"]);

    let early = look_up(&fx).await?;
    assert_eq!(
        (early.status.as_str(), early.not_found_confirmed),
        ("nao_localizada", false)
    );
    close().await.assert_invalid(&["nfse"]);

    five_minutes_later(fx.invoice_id).await?;
    assert!(look_up(&fx).await?.not_found_confirmed);
    fake.push_query(Err(NfseTransportError::Timeout));
    assert_eq!(look_up(&fx).await?.status, "incerta");
    close().await.assert_invalid(&["nfse"]);

    assert!(look_up(&fx).await?.not_found_confirmed);
    fake.push_emit(Err(NfseTransportError::Timeout));
    assert_eq!(issue(&fx, &fake).await?.status, "incerta");
    close().await.assert_invalid(&["nfse"]);
    assert!(!look_up(&fx).await?.not_found_confirmed, "the resend starts a new wait");
    Ok(())
}

#[laravel::test]
async fn a_closed_test_attempt_needs_no_portal_and_never_limits_the_next_one(app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    fake.push_emit(Err(NfseTransportError::Timeout));
    issue(&fx, &fake).await?;
    let doc = look_up(&fx).await?;
    let body = json!({ "document_id": doc.id, "reason_text": REASON });
    post(&app, &fx, &fx.admin, "encerramento", body).await.assert_redirect();
    assert_eq!(current(&fx).await?.status, "encerrada_sem_nota");
    assert_eq!(issue(&fx, &fake).await?.status, "autorizada");
    Ok(())
}
