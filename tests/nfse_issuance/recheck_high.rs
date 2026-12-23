//! Re-check regression tests for HIGH findings #1, #2, #4, #5, #6 and B2 claim race (#439, ADR 0086).

use std::sync::Arc;

use crate::common::finance;
use app::models::{Contact, FirmUser, LegalCase, User};
use app::services::nfse::{
    self, FakeNfseProvider, NfseTransportError, QueryDpsOutcome, UpdateNfseSettingsInput,
    install_test_provider_for_firm,
};
use app::services::{invoicing, payments, timesheets};
use laravel::crypt::{self, Encrypted};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

use super::fixtures::national_settings;
use super::lifecycle_and_http::{
    TAKER_CNPJ, TEST_CNPJ, current_confirmation, sao_paulo_simples_settings,
    setup_sao_paulo_simples_firm_and_emitted_invoice,
};
use super::sao_paulo_city::city_client;

async fn enable_prod(firm: &app::models::Firm, admin: &User) -> laravel::Result<()> {
    let mut prod = sao_paulo_simples_settings();
    prod.environment = "producao".to_owned();
    prod.confirm_production = true;
    nfse::save_settings(firm, admin, prod).await?;
    Ok(())
}

async fn clear_invoice_mirror_for_sync_test(firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("ALTER TABLE invoices DISABLE TRIGGER USER")
            .statement()
            .await?;
        tx.query(
            "UPDATE invoices SET nsfe_number = NULL, nsfe_issued_on = NULL, nsfe_xml_encrypted = NULL
             WHERE firm_id = $1 AND id = $2",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .update()
        .await?;
        tx.query("ALTER TABLE invoices ENABLE TRIGGER USER").statement().await?;
        Ok(())
    })
    .await
}

#[laravel::test]
async fn out_of_sync_authorized_note_repairs_offline_and_cancels_cleanly(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert!(!doc.invoice_out_of_sync);

    // #1: simulate empty mirror -> summary flags `invoice_out_of_sync`, lookup repairs with 0 network calls
    clear_invoice_mirror_for_sync_test(fx.firm.id, fx.invoice_id).await?;
    let latest = nfse::latest_documents_by_invoice(fx.firm.id).await?;
    assert!(latest[&fx.invoice_id].invoice_out_of_sync);

    let repaired = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert!(!repaired.invoice_out_of_sync);
    assert!(fake.recorded_queries().is_empty(), "#1: mirror repair must be offline");
    let inv_num = db::query!("SELECT nsfe_number FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    assert_eq!(inv_num, doc.nfse_number);

    // #1: cancelling an out-of-sync `autorizada` note with empty mirror must skip NULL->NULL update
    clear_invoice_mirror_for_sync_test(fx.firm.id, fx.invoice_id).await?;
    let cancelled = nfse::cancel_authorized(
        fx.firm.id,
        fx.invoice_id,
        "1",
        "Cancelamento fora de sincronismo",
        &fx.admin,
    )
    .await?;
    assert_eq!(cancelled.status, "cancelada");
    Ok(())
}

#[laravel::test]
async fn failed_finalize_fallback_still_persists_authorized_xml_on_nfse_documents(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    let incerta = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;

    occupy_invoice_nsfe_number(fx.invoice_id, "EXTERNAL-1").await?;
    let recovered = FakeNfseProvider::sample_authorized(&incerta.dps_id, "20260777", laravel::now().timestamp());
    fake.push_query(Ok(QueryDpsOutcome::Found(recovered)));
    assert!(
        nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin)
            .await
            .is_err()
    );

    let row = db::query!(
        "SELECT status, nfse_number, (authorized_xml_encrypted IS NOT NULL)
         FROM nfse_documents WHERE id = {incerta.id}"
    )
    .select_one_as::<(String, Option<String>, bool)>()
    .await?
    .expect("doc");
    assert_eq!(row.0, "autorizada", "fallback must persist autorizada");
    assert_eq!(row.1.as_deref(), Some("20260777"));
    assert!(row.2, "fallback must persist encrypted authorized XML");
    Ok(())
}

async fn occupy_invoice_nsfe_number(invoice_id: i64, number: &str) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_nsfe_write','on',true)")
            .statement()
            .await?;
        tx.query("UPDATE invoices SET nsfe_number = $1, nsfe_issued_on = '2026-12-22' WHERE id = $2")
            .bind(number)
            .bind(invoice_id)
            .update()
            .await?;
        Ok(())
    })
    .await
}

#[laravel::test]
async fn identity_conflict_stores_returned_xml_and_admin_closes_conflict_to_allow_reissue(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    fake.push_emit(Err(NfseTransportError::Timeout));
    let incerta = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    let foreign = FakeNfseProvider::sample_authorized_full(
        &incerta.dps_id,
        "20269999",
        TEST_CNPJ,
        TAKER_CNPJ,
        999_900,
        laravel::now().timestamp(),
    );
    let foreign_key = foreign.access_key.clone();
    fake.push_query(Ok(QueryDpsOutcome::Found(foreign)));
    let conflicted = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(conflicted.rejection_code.as_deref(), Some("CONFLITO_NOTA"));
    assert!(conflicted.has_authorized_xml, "#4: must store returned XML on conflict");
    assert_eq!(
        conflicted.access_key, foreign_key,
        "#4: must store access_key on conflict"
    );
    app.get(format!("/erp/financeiro/faturamento/{}/nfse/xml", fx.invoice_id))
        .acting_as(&fx.admin)
        .await
        .assert_status(404);

    assert_conflict_close_permissions_and_reissue(&app, &fx, &fake, &confirm, &incerta.dps_id).await
}

async fn assert_conflict_close_permissions_and_reissue(
    app: &Application,
    fx: &super::lifecycle_and_http::NfseFixture,
    fake: &FakeNfseProvider,
    confirm: &nfse::PreviewConfirmation,
    old_dps_id: &str,
) -> laravel::Result<()> {
    assert_conflict_close_guards(app, fx).await?;
    app.post(format!("/erp/financeiro/faturamento/{}/nfse/conflito", fx.invoice_id))
        .acting_as(&fx.admin)
        .json(json!({
            "reason_text": "Nota 20269999 emitida por outro sistema; serie dedicada configurada",
            "confirm_not_ours": true
        }))
        .await
        .assert_redirect();

    let audit_meta = db::query!(
        "SELECT metadata FROM activity_log WHERE firm_id = {fx.firm.id} AND action = 'finance.nfse.conflict_closed'"
    )
    .scalar::<serde_json::Value>()
    .await?
    .expect("audit metadata");
    assert_eq!(audit_meta["found_nfse_number"], "20269999");
    assert!(audit_meta["found_access_key"].as_str().is_some_and(|v| !v.is_empty()));

    let reissued = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, confirm, fake).await?;
    assert_eq!(reissued.status, "autorizada");
    assert_ne!(reissued.dps_id, old_dps_id);
    Ok(())
}

async fn assert_conflict_close_guards(
    app: &Application,
    fx: &super::lifecycle_and_http::NfseFixture,
) -> laravel::Result<()> {
    let non_admin = create_non_admin_member(fx.firm.id).await?;
    let path = format!("/erp/financeiro/faturamento/{}/nfse/conflito", fx.invoice_id);
    app.post(&path)
        .acting_as(&non_admin)
        .json(json!({ "reason_text": "Tentativa sem permissao de administrador", "confirm_not_ours": true }))
        .await
        .assert_status(403);
    let missing_confirm = app
        .post(&path)
        .acting_as(&fx.admin)
        .json(json!({ "reason_text": "Sem confirmacao explicita de nota de terceiro" }))
        .await;
    missing_confirm.assert_status(422);
    assert!(
        missing_confirm.json()["errors"]["confirm_not_ours"].is_array(),
        "M3: 422 must report errors.confirm_not_ours"
    );
    app.post(&path)
        .acting_as(&fx.admin)
        .json(json!({ "reason_text": "curta", "confirm_not_ours": true }))
        .await
        .assert_status(422);
    Ok(())
}

pub(super) async fn create_non_admin_member(firm_id: i64) -> laravel::Result<User> {
    let user = create!(User::factory() {}).await?;
    let profile_id = db::query!("SELECT id FROM profiles WHERE name = 'AutonomousLawyer' LIMIT 1")
        .scalar::<i64>()
        .await?
        .expect("profile");
    create!(FirmUser {
        firm_id: firm_id,
        user_id: user.id,
        profile_id: profile_id,
        active: true,
    })
    .await?;
    Ok(user)
}

#[laravel::test]
async fn stale_preparada_resume_refreshes_taker_and_authorizes_without_false_conflict(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let prep_id = "DPS355030821122233300018100001000000000000091";
    let old_taker_enc = crypt::encrypt_string("99999999000191")?;
    db::query!(
        "INSERT INTO nfse_documents (
            firm_id, invoice_id, provider, environment, status, dps_series, dps_number, dps_id,
            issuer_cnpj, taker_document_encrypted, service_gross_cents, created_at, updated_at
         ) VALUES (
            {fx.firm.id}, {fx.invoice_id}, 'sefin_nacional', 'homologacao', 'preparada', '00001', 91, {prep_id},
            {TEST_CNPJ}, {old_taker_enc}, 50000, NOW() - interval '5 minutes', NOW() - interval '5 minutes'
         )"
    )
    .insert()
    .await?;

    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    let resumed = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(resumed.status, "autorizada", "#4: resume must refresh taker & gross");
    let stored =
        db::query!("SELECT taker_document_encrypted, service_gross_cents FROM nfse_documents WHERE id = {resumed.id}")
            .select_one_as::<(Option<Encrypted<String>>, i64)>()
            .await?
            .expect("row");
    assert_eq!(stored.0.as_ref().map(|v| v.as_str()), Some(TAKER_CNPJ));
    assert_eq!(stored.1, 100_000);
    Ok(())
}

#[laravel::test]
async fn an_invoice_keeps_its_iss_rate_and_an_older_one_must_match_the_settings(
    app: Application,
) -> laravel::Result<()> {
    app.travel_to("2026-12-22T15:00:00Z".parse::<Timestamp>()?);
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    db::query!(
        "UPDATE firms SET tax_regime = 'lucro_presumido', iss_fixo = FALSE, iss_retention_bps = 200 WHERE id = {fx.firm.id}"
    )
    .update()
    .await?;
    let inv_id = emit_company_invoice_for_iss_test(fx.firm.id, fx.admin.id).await?;
    let iss = db::query!("SELECT iss_cents FROM invoices WHERE id = {inv_id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(iss, Some(2_000), "2% ISS on R$ 1.000,00 must be R$ 20,00");

    save_city_client_of(inv_id, &fx.firm, &fx.admin).await?;

    // The invoice keeps the 2% it was issued with, whatever the firm charges later.
    db::query!("UPDATE firms SET iss_retention_bps = 500 WHERE id = {fx.firm.id}")
        .update()
        .await?;
    for rate in [None, Some(500)] {
        nfse::save_settings(&fx.firm, &fx.admin, non_simples_with_ibscbs(rate)).await?;
        let preview = nfse::preview_for_invoice(fx.firm.id, inv_id).await?;
        assert_eq!(preview.blocking_issues, Vec::<String>::new());
    }

    // An invoice from before the rate was kept is compared with the current settings.
    forget_invoice_iss_rate(inv_id).await?;
    nfse::save_settings(&fx.firm, &fx.admin, non_simples_with_ibscbs(None)).await?;
    let p_missing = nfse::preview_for_invoice(fx.firm.id, inv_id).await?;
    assert!(!p_missing.can_issue);
    assert!(p_missing.blocking_issues.iter().any(|m| m.contains("alíquota de ISS")));

    assert_iss_rate_change_blocks_and_realigns(&fx.firm, &fx.admin, inv_id).await
}

async fn save_city_client_of(invoice_id: i64, firm: &app::models::Firm, admin: &User) -> laravel::Result<()> {
    let client = db::query!("SELECT client_contact_id FROM invoices WHERE id = {invoice_id}")
        .scalar::<i64>()
        .await?
        .expect("client");
    nfse::save_client_details(firm.id, client, admin.id, city_client()).await
}

/// As if the invoice was issued before its ISS rate was kept.
pub(super) async fn forget_invoice_iss_rate(invoice_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("ALTER TABLE invoices DISABLE TRIGGER USER")
            .statement()
            .await?;
        tx.query("UPDATE invoices SET iss_rate_bps = NULL WHERE id = $1")
            .bind(invoice_id)
            .update()
            .await?;
        tx.query("ALTER TABLE invoices ENABLE TRIGGER USER").statement().await?;
        Ok(())
    })
    .await
}

pub(super) async fn emit_company_invoice_for_iss_test(firm_id: i64, admin_id: i64) -> laravel::Result<i64> {
    let (client_id, case_id) = create_company_client_and_case(firm_id, admin_id).await?;
    let member_id = finance::member_id(firm_id, admin_id).await?;
    payments::save_payer_document(firm_id, client_id, "cnpj", TAKER_CNPJ, member_id, admin_id).await?;
    let entry_id = insert_company_time_entry(firm_id, member_id, case_id).await?;
    let cat_id = finance::category(firm_id, "honorarios_contratuais").await?;
    let draft_id = invoicing::create_draft(
        firm_id,
        client_id,
        &[entry_id],
        "2026-12-01",
        false,
        None,
        None,
        admin_id,
    )
    .await?;
    invoicing::emit_with_input(
        firm_id,
        draft_id,
        Some(cat_id),
        Some("2026-12-30"),
        Some("2026-12-22"),
        admin_id,
    )
    .await?;
    Ok(draft_id)
}

async fn create_company_client_and_case(firm_id: i64, admin_id: i64) -> laravel::Result<(i64, i64)> {
    let client = create!(Contact::factory() {
        firm_id: firm_id,
        contact_type: "client",
        status: "active",
        name: "Empresa Tomadora Ltda",
    })
    .await?;
    db::query!("UPDATE contacts SET is_company = TRUE WHERE id = {client.id}")
        .update()
        .await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm_id,
        contact_id: Some(client.id),
        responsible_user_id: Some(admin_id),
    })
    .await?;
    Ok((client.id, case.id))
}

async fn insert_company_time_entry(firm_id: i64, member_id: i64, case_id: i64) -> laravel::Result<i64> {
    let desc = timesheets::encrypt_description("Honorarios empresariais")?;
    Ok(db::query!(
        "INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
         VALUES ({firm_id},{member_id},{case_id},'2026-12-05',60,{desc},true,'aprovado',100000,'associado_pleno') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("entry"))
}

async fn assert_iss_rate_change_blocks_and_realigns(
    firm: &app::models::Firm,
    admin: &User,
    inv_id: i64,
) -> laravel::Result<()> {
    db::query!("UPDATE firms SET iss_retention_bps = 500 WHERE id = {firm.id}")
        .update()
        .await?;
    nfse::save_settings(firm, admin, non_simples_with_ibscbs(Some(500))).await?;
    let p_mismatch = nfse::preview_for_invoice(firm.id, inv_id).await?;
    assert!(!p_mismatch.can_issue, "#5: 2% invoice vs 5% settings must block");
    assert!(
        p_mismatch
            .blocking_issues
            .iter()
            .any(|m| m.contains("Divergência no valor do ISS"))
    );
    db::query!("UPDATE firms SET iss_retention_bps = 200 WHERE id = {firm.id}")
        .update()
        .await?;
    nfse::save_settings(firm, admin, non_simples_with_ibscbs(Some(200))).await?;
    assert!(nfse::preview_for_invoice(firm.id, inv_id).await?.can_issue);
    Ok(())
}

fn non_simples_with_ibscbs(iss_rate_bps: Option<i32>) -> UpdateNfseSettingsInput {
    let mut s = national_settings();
    s.iss_rate_bps = iss_rate_bps;
    s
}

#[laravel::test]
async fn b2_claim_tx_refuses_manual_nsfe_recorded_after_preview_passed(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    let (locked_tx, locked_rx) = tokio::sync::oneshot::channel();
    let (commit_tx, commit_rx) = tokio::sync::oneshot::channel();
    let holder = laravel::task::spawn(lock_invoice_then_write_manual_nsfe(fx.invoice_id, locked_tx, commit_rx));
    locked_rx.await.expect("locked");

    let fake_c = fake.clone();
    let admin = fx.admin.clone();
    let (firm_id, inv_id) = (fx.firm.id, fx.invoice_id);
    let issuer =
        laravel::task::spawn(async move { nfse::issue_for_invoice(firm_id, inv_id, &admin, &confirm, &fake_c).await });
    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    let _ = commit_tx.send(());

    holder.await.expect("holder join")?;
    let res = issuer.await.expect("issuer join");
    assert!(
        res.is_err(),
        "B2: claim tx must refuse manual NFS-e even after preview passed"
    );
    assert!(fake.recorded_emits().is_empty());
    Ok(())
}

async fn lock_invoice_then_write_manual_nsfe(
    inv_id: i64,
    locked_tx: tokio::sync::oneshot::Sender<()>,
    commit_rx: tokio::sync::oneshot::Receiver<()>,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM invoices WHERE id = $1 FOR UPDATE")
            .bind(inv_id)
            .scalar::<i64>()
            .await?;
        let _ = locked_tx.send(());
        let _ = commit_rx.await;
        tx.query("SELECT set_config('actaz.invoice_nsfe_write','on',true)")
            .statement()
            .await?;
        tx.query("UPDATE invoices SET nsfe_number = 'MANUAL-RACE', nsfe_issued_on = '2026-12-22' WHERE id = $1")
            .bind(inv_id)
            .update()
            .await?;
        Ok(())
    })
    .await
}
