//! Hardening tests for NFS-e High/Medium/Low review items (H2, H5, H6, H8, M3–M6, L3) (#439, ADR 0086).

use std::sync::Arc;

use app::models::{FirmUser, User};
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::member_removal;
use app::services::nfse::{
    self, CancelNfseOutcome, FakeNfseProvider, NfseTransportError, QueryCancellationOutcome, UpdateNfseSettingsInput,
    install_test_provider_for_firm,
};
use app::services::pdf::{self, FakePdfRenderer};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::lifecycle_and_http::{
    current_confirmation, emit_test_invoice_with_opts, sao_paulo_simples_settings,
    setup_sao_paulo_simples_firm_and_emitted_invoice,
};

async fn enable_prod(firm: &app::models::Firm, admin: &User) -> laravel::Result<()> {
    let mut prod = sao_paulo_simples_settings();
    prod.environment = "producao".to_owned();
    prod.confirm_production = true;
    nfse::save_settings(firm, admin, prod).await?;
    Ok(())
}

fn non_simples_settings(with_ibscbs: bool) -> UpdateNfseSettingsInput {
    let mut s = sao_paulo_simples_settings();
    s.op_simp_nac = Some("1".to_owned());
    s.reg_ap_trib_sn = None;
    // São Paulo issues for firms outside Simples itself; this city uses the national system.
    s.municipality_ibge = Some("4106902".to_owned());
    s.municipality_convenio = "emissor_nacional".to_owned();
    if with_ibscbs {
        s.ibscbs_c_ind_op = Some("030101".to_owned());
        s.ibscbs_cst = Some("000".to_owned());
        s.ibscbs_c_class_trib = Some("000001".to_owned());
    }
    s
}

async fn timeout_cancel_once(
    fx: &super::lifecycle_and_http::NfseFixture,
    fake: &FakeNfseProvider,
    reason: &str,
) -> laravel::Result<nfse::NfseDocumentSummary> {
    fake.push_cancel(Err(NfseTransportError::Timeout));
    nfse::cancel_authorized(fx.firm.id, fx.invoice_id, "1", reason, &fx.admin).await
}

async fn age_cancelando_doc(invoice_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE nfse_documents SET last_request_at = NOW() - interval '5 minutes'
         WHERE invoice_id = {invoice_id} AND status = 'cancelando'"
    )
    .update()
    .await?;
    Ok(())
}

#[laravel::test]
async fn cancellation_timeout_stays_cancelando_and_resolves_via_event_query(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;

    let pending = timeout_cancel_once(&fx, &fake, "Timeout simulado no cancelamento").await?;
    assert_eq!(pending.status, "cancelando");

    // #3: immediate lookup before 120s window must be refused
    assert!(
        nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin)
            .await
            .is_err()
    );

    // #3: after 120s, a 404 NotFound MUST keep `cancelando` (never revert to `autorizada`)
    age_cancelando_doc(fx.invoice_id).await?;
    fake.push_cancel_query(Ok(QueryCancellationOutcome::NotFound));
    let still_pending = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(still_pending.status, "cancelando");
    assert_eq!(
        still_pending.rejection_code.as_deref(),
        Some("CANCELAMENTO_NAO_LOCALIZADO")
    );

    age_cancelando_doc(fx.invoice_id).await?;
    fake.push_cancel_query(Ok(QueryCancellationOutcome::Cancelled {
        event_xml: "<evento><infEvento><cStat>135</cStat><e101101/></infEvento></evento>".to_owned(),
    }));
    let cancelled = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(cancelled.status, "cancelada");
    assert_eq!(invoice_nsfe_number_opt(fx.invoice_id).await?, None);
    assert_explicit_cancel_refusal_reverts(&fx, &fake, &confirm).await
}

async fn invoice_nsfe_number_opt(invoice_id: i64) -> laravel::Result<Option<String>> {
    Ok(db::query!("SELECT nsfe_number FROM invoices WHERE id = {invoice_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten())
}

async fn assert_explicit_cancel_refusal_reverts(
    fx: &super::lifecycle_and_http::NfseFixture,
    fake: &FakeNfseProvider,
    confirm: &nfse::PreviewConfirmation,
) -> laravel::Result<()> {
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, confirm, fake).await?;
    fake.push_cancel(Ok(CancelNfseOutcome::Rejected {
        code: "E0822".to_owned(),
        message: "Prazo de cancelamento encerrado".to_owned(),
    }));
    assert!(
        nfse::cancel_authorized(
            fx.firm.id,
            fx.invoice_id,
            "1",
            "Tentativa fora do prazo municipal",
            &fx.admin
        )
        .await
        .is_err()
    );
    let latest = nfse::latest_documents_by_invoice(fx.firm.id).await?;
    assert_eq!(latest[&fx.invoice_id].status, "autorizada");
    Ok(())
}

#[laravel::test]
async fn settings_changed_between_preview_and_click_is_rejected(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let stale_confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    let mut updated = sao_paulo_simples_settings();
    updated.municipal_registration = Some("99887766".to_owned());
    nfse::save_settings(&fx.firm, &fx.admin, updated).await?;

    let fake = FakeNfseProvider::new();
    let res = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &stale_confirm, &fake).await;
    assert!(res.is_err(), "H5: stale settings_revision must be refused");
    assert!(fake.recorded_emits().is_empty());
    Ok(())
}

#[laravel::test]
async fn tax_consistency_and_ibscbs_guards_block_contradictions_and_open_2027_or_public_body(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;

    nfse::save_settings(&fx.firm, &fx.admin, non_simples_settings(false)).await?;
    let p_mismatch = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert!(
        !p_mismatch.can_issue
            && p_mismatch
                .blocking_issues
                .iter()
                .any(|m| m.contains("Divergência tributária"))
    );

    db::query!("UPDATE firms SET tax_regime = 'lucro_presumido', iss_fixo = FALSE WHERE id = {fx.firm.id}")
        .update()
        .await?;
    let p_no_ibscbs = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert!(!p_no_ibscbs.can_issue && p_no_ibscbs.blocking_issues.iter().any(|m| m.contains("cClassTrib")));

    nfse::save_settings(&fx.firm, &fx.admin, non_simples_settings(true)).await?;
    assert!(nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?.can_issue);

    let gov_inv = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2026-12-01", true).await?;
    let p_gov = nfse::preview_for_invoice(fx.firm.id, gov_inv).await?;
    assert!(!p_gov.can_issue && p_gov.blocking_issues.iter().any(|m| m.contains("E0903")));

    let inv_2027 = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2027-01-01", false).await?;
    let p_2027 = nfse::preview_for_invoice(fx.firm.id, inv_2027).await?;
    assert!(!p_2027.can_issue && p_2027.blocking_issues.iter().any(|m| m.contains("2027")));
    Ok(())
}

#[laravel::test]
async fn custody_disabled_blocks_load_and_production_requires_fresh_confirmation(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    nfse::set_firm_cert_custody(&fx.firm, &fx.admin, false, false).await?;
    assert!(nfse::active_certificate_summary(fx.firm.id).await?.is_none());
    assert!(!nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?.can_issue);

    enable_prod(&fx.firm, &fx.admin).await?;
    nfse::save_settings(&fx.firm, &fx.admin, sao_paulo_simples_settings()).await?;
    let mut prod_unconfirmed = sao_paulo_simples_settings();
    prod_unconfirmed.environment = "producao".to_owned();
    prod_unconfirmed.confirm_production = false;
    assert!(
        nfse::save_settings(&fx.firm, &fx.admin, prod_unconfirmed)
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn danfse_reads_authorized_xml_sequence_is_upward_only_and_lgpd_exports_nfse(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    assert_eq!(
        nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake)
            .await?
            .status,
        "autorizada"
    );

    let contact_id = db::query!("SELECT client_contact_id FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?
        .expect("contact_id");
    db::query!("UPDATE contacts SET name = 'Nome Alterado Depois Ltda' WHERE id = {contact_id}")
        .update()
        .await?;
    let renderer = FakePdfRenderer::new();
    let printable = nfse::printable_document_for_invoice(fx.firm.id, fx.invoice_id).await?;
    pdf::render(&*renderer, printable).await?;
    let html = &renderer.pages()[0].html;
    assert!(html.contains("Cliente Modelo Ltda") && !html.contains("Nome Alterado Depois"));

    assert_sequence_upward_only(&fx.firm, &fx.admin).await?;
    let pkg = build_contact_export_package(fx.firm.id, contact_id).await?;
    assert_eq!(pkg.nfse_documents.len(), 1);
    assert_eq!(pkg.nfse_documents[0].invoice_id, fx.invoice_id);
    Ok(())
}

async fn assert_sequence_upward_only(firm: &app::models::Firm, admin: &User) -> laravel::Result<()> {
    let mut up = sao_paulo_simples_settings();
    up.next_dps_number = Some(50);
    assert_eq!(nfse::save_settings(firm, admin, up).await?.next_dps_number, 50);
    let audit = db::query!(
        "SELECT COUNT(*) FROM activity_log WHERE firm_id = {firm.id} AND action = 'finance.nfse.sequence_adjusted'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(audit, Some(1));
    let mut down = sao_paulo_simples_settings();
    down.next_dps_number = Some(10);
    assert!(nfse::save_settings(firm, admin, down).await.is_err());
    Ok(())
}

#[laravel::test]
async fn member_removal_pseudonymizes_firm_certificate_usage_logs(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let (_, extra_member) = add_second_member_to_firm(fx.firm.id).await?;
    nfse::custody::append_usage_log(
        fx.firm.id,
        Some(fx.cert_id),
        Some(extra_member.user_id),
        None,
        nfse::custody::ACTION_NFSE_QUERY,
        "ok",
    )
    .await?;
    let report = member_removal::remove(&extra_member).await?;
    let pseudo = db::query!(
        "SELECT actor_pseudonym FROM firm_certificate_usage_logs
         WHERE firm_id = {fx.firm.id} AND actor_pseudonym = {report.pseudonym}"
    )
    .scalar::<String>()
    .await?;
    assert_eq!(pseudo.as_deref(), Some(report.pseudonym.as_str()));
    Ok(())
}

async fn add_second_member_to_firm(firm_id: i64) -> laravel::Result<(User, FirmUser)> {
    let user = create!(User::factory() {}).await?;
    let profile_id = db::query!("SELECT id FROM profiles WHERE name = 'AutonomousLawyer' LIMIT 1")
        .scalar::<i64>()
        .await?
        .expect("profile");
    let member = create!(FirmUser {
        firm_id: firm_id,
        user_id: user.id,
        profile_id: profile_id,
        active: true,
    })
    .await?;
    Ok((user, member))
}
