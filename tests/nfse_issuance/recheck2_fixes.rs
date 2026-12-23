//! Second re-check tests (part 1): M1 (`cancelando` exit + Config revert + `is_stale`),
//! M2 (cancel refusal queries events), and two-connection lock-order deadlock regression (#439).

use std::sync::Arc;

use app::models::User;
use app::services::nfse::{
    self, CancelNfseOutcome, FakeNfseProvider, NfseEnvironment, NfseTransportError, QueryCancellationOutcome,
    QueryDpsOutcome, install_test_provider_for_firm,
};
use laravel::db;
use laravel::testing::prelude::*;

use super::lifecycle_and_http::{
    NfseFixture, TAKER_CNPJ, TEST_CNPJ, current_confirmation, emit_test_invoice_with_opts, sao_paulo_simples_settings,
    setup_sao_paulo_simples_firm_and_emitted_invoice,
};

pub(super) async fn enable_prod(firm: &app::models::Firm, admin: &User) -> laravel::Result<()> {
    let mut prod = sao_paulo_simples_settings();
    prod.environment = "producao".to_owned();
    prod.confirm_production = true;
    nfse::save_settings(firm, admin, prod).await?;
    Ok(())
}

async fn age_cancelando(invoice_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE nfse_documents SET updated_at = NOW() - interval '5 minutes'
         WHERE invoice_id = {invoice_id} AND status = 'cancelando'"
    )
    .update()
    .await?;
    Ok(())
}

#[laravel::test]
async fn m1_cancel_config_error_reverts_and_stale_cancelando_retries_after_event_query(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;

    assert_config_error_reverts_and_fresh_cancelando_blocks(&fx, &fake).await?;
    assert_stale_cancelando_resends_on_not_found(&fx, &fake).await?;
    assert_stale_cancelando_adopts_found_cancel_without_resend(&fx, &fake).await
}

async fn assert_config_error_reverts_and_fresh_cancelando_blocks(
    fx: &NfseFixture,
    fake: &FakeNfseProvider,
) -> laravel::Result<()> {
    fake.push_cancel(Err(NfseTransportError::Config("missing key".to_owned())));
    assert!(
        nfse::cancel_authorized(
            fx.firm.id,
            fx.invoice_id,
            "1",
            "Cancelamento com erro de config",
            &fx.admin
        )
        .await
        .is_err()
    );
    assert_eq!(
        nfse::latest_documents_by_invoice(fx.firm.id).await?[&fx.invoice_id].status,
        "autorizada"
    );

    fake.push_cancel(Err(NfseTransportError::Timeout));
    let pending =
        nfse::cancel_authorized(fx.firm.id, fx.invoice_id, "1", "Cancelamento com timeout M1", &fx.admin).await?;
    assert_eq!(pending.status, "cancelando");
    assert!(!pending.is_stale);
    assert!(
        nfse::cancel_authorized(fx.firm.id, fx.invoice_id, "1", "Tentativa imediata recusada", &fx.admin)
            .await
            .is_err()
    );
    Ok(())
}

async fn assert_stale_cancelando_resends_on_not_found(
    fx: &NfseFixture,
    fake: &FakeNfseProvider,
) -> laravel::Result<()> {
    age_cancelando(fx.invoice_id).await?;
    let stale_summary = nfse::latest_documents_by_invoice(fx.firm.id).await?;
    assert!(
        stale_summary[&fx.invoice_id].is_stale,
        "M1: stale cancelando sets is_stale"
    );

    fake.push_cancel_query(Ok(QueryCancellationOutcome::NotFound));
    let cancelled =
        nfse::cancel_authorized(fx.firm.id, fx.invoice_id, "1", "Reenvio seguro apos 120s M1", &fx.admin).await?;
    assert_eq!(cancelled.status, "cancelada");
    let cancels = fake.recorded_cancels();
    assert_eq!(cancels.len(), 3);
    assert_eq!(cancels[1].access_key, cancels[2].access_key);
    Ok(())
}

async fn assert_stale_cancelando_adopts_found_cancel_without_resend(
    fx: &NfseFixture,
    fake: &FakeNfseProvider,
) -> laravel::Result<()> {
    let inv2 = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2026-12-01", false).await?;
    let c2 = current_confirmation(fx.firm.id, inv2).await?;
    nfse::issue_for_invoice(fx.firm.id, inv2, &fx.admin, &c2, fake).await?;
    fake.push_cancel(Err(NfseTransportError::Timeout));
    nfse::cancel_authorized(fx.firm.id, inv2, "1", "Cancelamento ja aceito na receita", &fx.admin).await?;
    age_cancelando(inv2).await?;

    let count_before = fake.recorded_cancels().len();
    fake.push_cancel_query(Ok(QueryCancellationOutcome::Cancelled {
        event_xml: "<evento><infEvento><e101101/></infEvento></evento>".to_owned(),
    }));
    let done = nfse::cancel_authorized(fx.firm.id, inv2, "1", "Nova tentativa consulta primeiro", &fx.admin).await?;
    assert_eq!(done.status, "cancelada");
    assert_eq!(fake.recorded_cancels().len(), count_before);
    Ok(())
}

#[laravel::test]
async fn m2_cancel_refusal_queries_events_before_deciding_state(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;

    assert_refusal_adopts_existing_cancel(&fx, &fake).await?;
    assert_refusal_with_failed_query_stays_cancelando(&fx, &fake, &confirm).await?;
    assert_refusal_with_not_found_reverts_to_autorizada(&fx, &fake).await
}

async fn assert_refusal_adopts_existing_cancel(fx: &NfseFixture, fake: &FakeNfseProvider) -> laravel::Result<()> {
    fake.push_cancel(Ok(CancelNfseOutcome::Rejected {
        code: "E0820".to_owned(),
        message: "NFS-e ja cancelada no portal".to_owned(),
    }));
    fake.push_cancel_query(Ok(QueryCancellationOutcome::Cancelled {
        event_xml: "<evento><infEvento><e101101/></infEvento></evento>".to_owned(),
    }));
    let cancelled = nfse::cancel_authorized(
        fx.firm.id,
        fx.invoice_id,
        "1",
        "Segunda tentativa de cancelamento",
        &fx.admin,
    )
    .await?;
    assert_eq!(cancelled.status, "cancelada");
    Ok(())
}

async fn assert_refusal_with_failed_query_stays_cancelando(
    fx: &NfseFixture,
    fake: &FakeNfseProvider,
    confirm: &nfse::PreviewConfirmation,
) -> laravel::Result<()> {
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, confirm, fake).await?;
    fake.push_cancel(Ok(CancelNfseOutcome::Rejected {
        code: "E0822".to_owned(),
        message: "Recusa com consulta indisponivel".to_owned(),
    }));
    fake.push_cancel_query(Err(NfseTransportError::Timeout));
    let pending = nfse::cancel_authorized(
        fx.firm.id,
        fx.invoice_id,
        "1",
        "Recusa e consulta com timeout",
        &fx.admin,
    )
    .await?;
    assert_eq!(pending.status, "cancelando");
    Ok(())
}

async fn assert_refusal_with_not_found_reverts_to_autorizada(
    fx: &NfseFixture,
    fake: &FakeNfseProvider,
) -> laravel::Result<()> {
    age_cancelando(fx.invoice_id).await?;
    fake.push_cancel_query(Ok(QueryCancellationOutcome::NotFound));
    fake.push_cancel(Ok(CancelNfseOutcome::Rejected {
        code: "E0822".to_owned(),
        message: "Prazo encerrado".to_owned(),
    }));
    fake.push_cancel_query(Ok(QueryCancellationOutcome::NotFound));
    assert!(
        nfse::cancel_authorized(
            fx.firm.id,
            fx.invoice_id,
            "1",
            "Recusa confirmada sem evento",
            &fx.admin
        )
        .await
        .is_err()
    );
    assert_eq!(
        nfse::latest_documents_by_invoice(fx.firm.id).await?[&fx.invoice_id].status,
        "autorizada"
    );
    Ok(())
}

#[laravel::test]
async fn two_connection_lock_order_prevents_deadlock_with_finalize(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    fake.push_emit(Err(NfseTransportError::Timeout));
    let incerta = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    let recovered = FakeNfseProvider::sample_authorized_for_env(
        NfseEnvironment::Producao,
        &incerta.dps_id,
        "20268888",
        TEST_CNPJ,
        TAKER_CNPJ,
        100_000,
        laravel::now().timestamp(),
    );
    fake.push_query(Ok(QueryDpsOutcome::Found(recovered)));

    let (locked_tx, locked_rx) = tokio::sync::oneshot::channel();
    let (firm_id, inv_id, doc_id) = (fx.firm.id, fx.invoice_id, incerta.id);
    let conn_a = laravel::task::spawn(hold_invoice_then_lock_doc(firm_id, inv_id, doc_id, locked_tx));
    locked_rx.await.expect("conn A locked invoices");
    let admin = fx.admin.clone();
    let conn_b = laravel::task::spawn(async move { nfse::reconcile_uncertain(firm_id, inv_id, &admin).await });

    conn_a.await.expect("conn A join")?;
    let finalized = conn_b.await.expect("conn B join")?;
    assert_eq!(finalized.status, "autorizada");
    assert!(!finalized.invoice_out_of_sync);
    Ok(())
}

#[laravel::test]
async fn consulta_with_document_id_resolves_test_note_beside_prod_and_enforces_invoice_firm_scope(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));

    // Issue a homologacao note that times out -> stays incerta
    let c_hom = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    let test_doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &c_hom, &fake).await?;
    assert_eq!(test_doc.environment, "homologacao");

    // Switch to producao and also have an uncertain production note on the same invoice
    enable_prod(&fx.firm, &fx.admin).await?;
    let c_prod = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    let prod_doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &c_prod, &fake).await?;
    assert_eq!(prod_doc.environment, "producao");

    assert_targeted_test_lookup_and_scope(&app, &fx, &fake, &test_doc, &prod_doc).await
}

async fn assert_targeted_test_lookup_and_scope(
    app: &Application,
    fx: &NfseFixture,
    fake: &FakeNfseProvider,
    test_doc: &nfse::NfseDocumentSummary,
    prod_doc: &nfse::NfseDocumentSummary,
) -> laravel::Result<()> {
    // Passing another invoice's id with test_doc.id -> 404 (strict invoice/firm scope)
    let inv2 = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2026-12-01", false).await?;
    app.post(format!("/erp/financeiro/faturamento/{inv2}/nfse/consulta"))
        .acting_as(&fx.admin)
        .json(serde_json::json!({ "document_id": test_doc.id }))
        .await
        .assert_status(404);

    // Passing test_doc.id on fx.invoice_id resolves ONLY the homologacao test note, leaving prod_doc incerta
    let recovered = FakeNfseProvider::sample_authorized(&test_doc.dps_id, "20260991", laravel::now().timestamp());
    fake.push_query(Ok(QueryDpsOutcome::Found(recovered)));
    app.post(format!("/erp/financeiro/faturamento/{}/nfse/consulta", fx.invoice_id))
        .acting_as(&fx.admin)
        .json(serde_json::json!({ "document_id": test_doc.id }))
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .equals(
            "status",
            "Consulta concluída: a NFS-e de teste foi confirmada em Homologação (SEM VALOR FISCAL; a fatura real não foi alterada).",
        );

    let test_after = nfse::latest_test_documents_by_invoice(fx.firm.id).await?;
    assert_eq!(test_after[&fx.invoice_id].status, "autorizada");
    let prod_status = db::query!("SELECT status FROM nfse_documents WHERE id = {prod_doc.id}")
        .scalar::<String>()
        .await?;
    assert_eq!(prod_status.as_deref(), Some("incerta"));
    Ok(())
}

async fn hold_invoice_then_lock_doc(
    firm_id: i64,
    inv_id: i64,
    doc_id: i64,
    locked_tx: tokio::sync::oneshot::Sender<()>,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(inv_id)
            .scalar::<i64>()
            .await?;
        let _ = locked_tx.send(());
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        tx.query("SELECT id FROM nfse_documents WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(doc_id)
            .scalar::<i64>()
            .await?;
        Ok(())
    })
    .await
}
