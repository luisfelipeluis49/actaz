//! Hardening tests for NFS-e High/Medium/Low review items (H2, H5, H6, H8, M3–M6, L3) (#439, ADR 0086).

use std::sync::Arc;

use app::models::{FirmUser, User};
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::member_removal;
use app::services::nfse::{
    self, CancelNfseOutcome, FakeNfseProvider, NfseTransportError, QueryCancellationOutcome,
    install_test_provider_for_firm,
};
use app::services::pdf::{self, FakePdfRenderer};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::fixtures::{national_fixture, national_settings};
use super::lifecycle_and_http::current_confirmation;

async fn enable_prod(firm: &app::models::Firm, admin: &User) -> laravel::Result<()> {
    let mut prod = national_settings();
    prod.environment = "producao".to_owned();
    prod.confirm_production = true;
    nfse::save_settings(firm, admin, prod).await?;
    Ok(())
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
async fn cancellation_timeout_stays_cancelando_and_resolves_via_event_query(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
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
async fn settings_changed_between_preview_and_click_is_rejected(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let stale_confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    let mut updated = national_settings();
    updated.municipal_registration = Some("99887766".to_owned());
    nfse::save_settings(&fx.firm, &fx.admin, updated).await?;

    let fake = FakeNfseProvider::new();
    let res = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &stale_confirm, &fake).await;
    assert!(res.is_err(), "H5: stale settings_revision must be refused");
    assert!(fake.recorded_emits().is_empty());
    Ok(())
}

/// The regime is stored twice, for invoicing and for the notes, and both must say the same.
#[laravel::test]
async fn settings_that_contradict_the_regime_of_the_firm_block_the_note(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    db::query!("UPDATE firms SET tax_regime = 'simples_nacional' WHERE id = {fx.firm.id}")
        .update()
        .await?;
    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    let issues = preview.blocking_issues.join("\n");
    assert!(
        !preview.can_issue && issues.contains("Divergência tributária"),
        "{issues}"
    );
    Ok(())
}

#[laravel::test]
async fn custody_disabled_blocks_load_and_production_requires_fresh_confirmation(
    app: Application,
) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    nfse::set_firm_cert_custody(&fx.firm, &fx.admin, false, false).await?;
    assert!(nfse::active_certificate_summary(fx.firm.id).await?.is_none());
    assert!(!nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?.can_issue);

    enable_prod(&fx.firm, &fx.admin).await?;
    nfse::save_settings(&fx.firm, &fx.admin, national_settings()).await?;
    let mut prod_unconfirmed = national_settings();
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
    app: Application,
) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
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
    let mut up = national_settings();
    up.next_dps_number = Some(50);
    assert_eq!(nfse::save_settings(firm, admin, up).await?.next_dps_number, 50);
    let audit = db::query!(
        "SELECT COUNT(*) FROM activity_log WHERE firm_id = {firm.id} AND action = 'finance.nfse.sequence_adjusted'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(audit, Some(1));
    let mut down = national_settings();
    down.next_dps_number = Some(10);
    assert!(nfse::save_settings(firm, admin, down).await.is_err());
    Ok(())
}

#[laravel::test]
async fn member_removal_pseudonymizes_firm_certificate_usage_logs(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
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
    let report = member_removal::remove(extra_member.user_id, &extra_member, &Default::default()).await?;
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
