//! HTTP feature, firm e-CNPJ custody, timeout idempotency, cancellation coordination,
//! validate-only mode, key rotation, and member-removal tests for NFS-e (#439, ADR 0086).

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::services::certificates::SecretBytes;
use app::services::nfse::routing::IBGE_SAO_PAULO;
use app::services::nfse::{
    self, EmitDpsOutcome, EnrollFirmCertInput, FakeNfseProvider, NfseTransportError, PreviewConfirmation,
    QueryDpsOutcome, UpdateNfseSettingsInput, install_test_provider_for_firm,
};
use app::services::{invoicing, payments, timesheets};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use crate::common::certs::{TaxIdExt, TestCertSpec, generate_ecnpj_pfx, generate_pfx};
use crate::common::finance;

pub(super) const TEST_CNPJ: &str = "11222333000181";
pub(super) const TAKER_CNPJ: &str = "99999999000191";

pub(super) struct NfseFixture {
    pub firm: Firm,
    pub admin: User,
    pub invoice_id: i64,
    pub cert_id: i64,
}

static NEXT_TEST_FIRM_ID: AtomicI64 = AtomicI64::new(10_000);

pub(super) async fn seeded_firm_and_admin() -> laravel::Result<(Firm, User)> {
    let next_id = NEXT_TEST_FIRM_ID.fetch_add(1, Ordering::Relaxed);
    db::query!("SELECT setval('firms_id_seq', {next_id}, false)")
        .statement()
        .await?;
    let firm = create!(Firm::factory() {}).await?;
    db::query!(
        "UPDATE firms SET legal_form = 'sociedade', tax_regime = 'simples_nacional', iss_fixo = FALSE WHERE id = {firm.id}"
    )
    .update()
    .await?;
    let firm = Firm::query().filter(Firm::id.eq(firm.id)).first_or_fail().await?;
    let admin = create!(User::factory() {}).await?;
    let profile_id = db::query!("SELECT id FROM profiles WHERE name = 'Administrator' LIMIT 1")
        .scalar::<i64>()
        .await?
        .expect("admin profile");
    create!(FirmUser {
        firm_id: firm.id,
        user_id: admin.id,
        profile_id: profile_id,
        active: true,
    })
    .await?;
    Ok((firm, admin))
}

async fn insert_billable_time_entry(firm_id: i64, member_id: i64, case_id: i64) -> laravel::Result<i64> {
    let desc = timesheets::encrypt_description("Honorarios advocaticios")?;
    Ok(db::query!(
        "INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
         VALUES ({firm_id},{member_id},{case_id},'2026-12-05',60,{desc},true,'aprovado',100000,'associado_pleno') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("time entry"))
}

pub(super) async fn emit_test_invoice_with_opts(
    firm_id: i64,
    admin_id: i64,
    competence_month: &str,
    public_body_payer: bool,
) -> laravel::Result<i64> {
    let client = create!(Contact::factory() {
        firm_id: firm_id,
        contact_type: "client",
        status: "active",
        name: "Cliente Modelo Ltda",
    })
    .await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm_id,
        contact_id: Some(client.id),
        responsible_user_id: Some(admin_id),
    })
    .await?;
    let member_id = finance::member_id(firm_id, admin_id).await?;
    payments::save_payer_document(firm_id, client.id, "cnpj", TAKER_CNPJ, member_id, admin_id).await?;
    let entry_id = insert_billable_time_entry(firm_id, member_id, case.id).await?;
    let category_id = finance::category(firm_id, "honorarios_contratuais").await?;
    let draft_id = invoicing::create_draft(
        firm_id,
        client.id,
        &[entry_id],
        competence_month,
        public_body_payer,
        None,
        None,
        admin_id,
    )
    .await?;
    invoicing::emit(firm_id, draft_id, category_id, "2026-12-30", "2026-12-22", admin_id).await?;
    Ok(draft_id)
}

pub(super) fn sao_paulo_simples_settings() -> UpdateNfseSettingsInput {
    UpdateNfseSettingsInput {
        enabled: true,
        environment: "homologacao".to_owned(),
        confirm_production: false,
        cnpj: Some(TEST_CNPJ.to_owned()),
        municipal_registration: Some("12345678".to_owned()),
        municipality_ibge: Some(IBGE_SAO_PAULO.to_owned()),
        municipality_convenio: "emissor_proprio".to_owned(),
        formerly_simples_migrated: false,
        op_simp_nac: Some("3".to_owned()),
        reg_ap_trib_sn: Some("1".to_owned()),
        reg_esp_trib: "0".to_owned(),
        national_service_code: Some("171401".to_owned()),
        municipal_service_code: None,
        nbs_code: None,
        ibscbs_c_ind_op: None,
        ibscbs_cst: None,
        ibscbs_c_class_trib: None,
        iss_rate_bps: Some(0),
        rps_taxation: None,
        own_pis_rate_bps: None,
        own_cofins_rate_bps: None,
        dps_series: Some("00001".to_owned()),
        next_dps_number: None,
    }
}

pub(super) fn confirm_from_preview(p: &nfse::NfsePreview) -> PreviewConfirmation {
    PreviewConfirmation {
        environment: p.environment.clone(),
        settings_revision: p.settings_revision,
        service_gross_cents: p.service_gross_cents.parse().expect("gross"),
        iss_cents: p.iss_cents.parse().expect("iss"),
        irrf_cents: p.irrf_cents.parse().expect("irrf"),
        csrf_cents: p.csrf_cents.parse().expect("csrf"),
        taker_digest: p.taker_digest.clone(),
    }
}

pub(super) async fn current_confirmation(firm_id: i64, invoice_id: i64) -> laravel::Result<PreviewConfirmation> {
    let p = nfse::preview_for_invoice(firm_id, invoice_id).await?;
    Ok(confirm_from_preview(&p))
}

pub(super) async fn setup_sao_paulo_simples_firm_and_emitted_invoice() -> laravel::Result<NfseFixture> {
    let (firm, admin) = seeded_firm_and_admin().await?;
    let invoice_id = emit_test_invoice_with_opts(firm.id, admin.id, "2026-12-01", false).await?;
    nfse::save_settings(&firm, &admin, sao_paulo_simples_settings()).await?;
    nfse::set_firm_cert_custody(&firm, &admin, true, true).await?;
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "FirmSecret#2026");
    let cert = nfse::enroll_firm_ecnpj(
        &firm,
        &admin,
        EnrollFirmCertInput {
            label: "e-CNPJ A1 SP".to_owned(),
            pfx_bytes: SecretBytes::new(pfx.pfx_bytes),
            pin: SecretBytes::from_string("FirmSecret#2026".to_owned()),
            consent_accepted: true,
            consent_version: "v1".to_owned(),
        },
    )
    .await?;
    Ok(NfseFixture {
        firm,
        admin,
        invoice_id,
        cert_id: cert.id,
    })
}

fn cert_input(label: &str, pfx_bytes: Vec<u8>, pin: &str) -> EnrollFirmCertInput {
    EnrollFirmCertInput {
        label: label.to_owned(),
        pfx_bytes: SecretBytes::new(pfx_bytes),
        pin: SecretBytes::from_string(pin.to_owned()),
        consent_accepted: true,
        consent_version: "v1".to_owned(),
    }
}

#[laravel::test]
async fn firm_ecnpj_custody_enforces_opt_in_and_rejects_ecpf(_app: Application) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin().await?;
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "Pin#1");

    // Disabled by default -> upload blocked
    assert!(
        nfse::enroll_firm_ecnpj(&firm, &admin, cert_input("Test", pfx.pfx_bytes, "Pin#1"))
            .await
            .is_err()
    );

    // Opt-in requires acknowledgement
    assert!(nfse::set_firm_cert_custody(&firm, &admin, true, false).await.is_err());
    nfse::set_firm_cert_custody(&firm, &admin, true, true).await?;

    // Personal e-CPF must be rejected from firm custody
    let ecpf = generate_pfx(TestCertSpec {
        common_name: "ADVOGADO:12345678909",
        tax_id_ext: Some(TaxIdExt::Cpf("12345678909")),
        not_before: (2026, 1, 1),
        not_after: (2028, 12, 31),
        is_ca: false,
        digital_signature: true,
        legacy_pbes1: false,
        password: "pw",
    });
    assert!(
        nfse::enroll_firm_ecnpj(&firm, &admin, cert_input("Personal", ecpf.pfx_bytes, "pw"))
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn firm_ecnpj_revocation_purges_secrets_blocks_cross_tenant_and_keeps_logs_append_only(
    _app: Application,
) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin().await?;
    let (other_firm, other_admin) = seeded_firm_and_admin().await?;
    nfse::set_firm_cert_custody(&firm, &admin, true, true).await?;
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "Pin#1");
    let enrolled = nfse::enroll_firm_ecnpj(&firm, &admin, cert_input("e-CNPJ", pfx.pfx_bytes, "Pin#1")).await?;

    assert!(
        nfse::revoke_firm_certificate(&other_firm, enrolled.id, &other_admin)
            .await
            .is_err()
    );
    assert!(
        db::query!("DELETE FROM firm_certificate_usage_logs WHERE firm_id = {firm.id}")
            .delete()
            .await
            .is_err()
    );

    nfse::revoke_firm_certificate(&firm, enrolled.id, &admin).await?;
    let purged = db::query!(
        "SELECT (wrapped_dek IS NULL AND pfx_ciphertext IS NULL AND pin_ciphertext IS NULL)
         FROM firm_certificates WHERE id = {enrolled.id}"
    )
    .scalar::<bool>()
    .await?;
    assert_eq!(purged, Some(true));
    assert!(nfse::revoke_firm_certificate(&firm, enrolled.id, &admin).await.is_err());
    Ok(())
}

#[laravel::test]
async fn production_gate_requires_admin_confirmation(app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(FakeNfseProvider::new()));
    let prod_err = app
        .patch("/erp/financeiro/faturamento/nfse/configuracoes")
        .acting_as(&fx.admin)
        .json(json!({
            "enabled": true,
            "environment": "producao",
            "confirm_production": false,
            "cnpj": TEST_CNPJ,
            "municipality_ibge": IBGE_SAO_PAULO,
            "municipality_convenio": "emissor_proprio",
            "op_simp_nac": "3",
            "reg_ap_trib_sn": "1",
            "reg_esp_trib": "0",
            "national_service_code": "171401",
            "dps_series": "00001"
        }))
        .await;
    prod_err.assert_invalid(&["confirm_production"]);
    Ok(())
}

#[laravel::test]
async fn human_issuance_renders_danfse_enforces_tenant_404_and_coordinates_cancellation(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let mut prod = sao_paulo_simples_settings();
    prod.environment = "producao".to_owned();
    prod.confirm_production = true;
    nfse::save_settings(&fx.firm, &fx.admin, prod).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let prev = assert_preview_ready(&app, &fx.admin, fx.invoice_id).await;

    app.post(format!("/erp/financeiro/faturamento/{}/nfse/emissao", fx.invoice_id))
        .acting_as(&fx.admin)
        .json(preview_confirm_json(&prev))
        .await
        .assert_redirect();
    assert_eq!(fake.recorded_emits().len(), 1);
    assert!(
        invoicing::cancel(fx.firm.id, fx.invoice_id, "Antes de cancelar nota", fx.admin.id)
            .await
            .is_err()
    );
    assert_danfse_xml_and_cross_tenant(&app, &fx.admin, fx.invoice_id).await?;

    app.post(format!(
        "/erp/financeiro/faturamento/{}/nfse/cancelamento",
        fx.invoice_id
    ))
    .acting_as(&fx.admin)
    .json(json!({ "reason_code": "1", "reason_text": "Erro de preenchimento identificado na conferencia" }))
    .await
    .assert_redirect();
    assert_eq!(fake.recorded_cancels().len(), 1);
    invoicing::cancel(fx.firm.id, fx.invoice_id, "Fatura cancelada apos NFS-e", fx.admin.id).await?;
    Ok(())
}

pub(super) fn preview_confirm_json(prev: &serde_json::Value) -> serde_json::Value {
    json!({
        "environment": prev["environment"],
        "settings_revision": prev["settings_revision"],
        "service_gross_cents": prev["service_gross_cents"],
        "iss_cents": prev["iss_cents"],
        "irrf_cents": prev["irrf_cents"],
        "csrf_cents": prev["csrf_cents"],
        "taker_digest": prev["taker_digest"]
    })
}

async fn assert_preview_ready(app: &Application, admin: &User, invoice_id: i64) -> serde_json::Value {
    let prev = app
        .get(format!("/erp/financeiro/faturamento/{invoice_id}/nfse/previa"))
        .acting_as(admin)
        .await;
    prev.assert_ok();
    let prev_json: serde_json::Value = prev.json();
    assert_eq!(prev_json["can_issue"], json!(true));
    assert_eq!(prev_json["provider_code"], json!("sefin_nacional"));
    prev_json
}

async fn assert_danfse_xml_and_cross_tenant(app: &Application, admin: &User, invoice_id: i64) -> laravel::Result<()> {
    let renderer = crate::common::pdf::fake_renderer(app);
    let danfse = app
        .get(format!("/erp/financeiro/faturamento/{invoice_id}/nfse/danfse"))
        .acting_as(admin)
        .await;
    danfse.assert_ok();
    assert!(danfse.text().starts_with("%PDF-"));
    let pages = renderer.pages();
    assert_eq!(pages.len(), 1);
    assert!(!pages[0].html.contains("SEM VALOR FISCAL"));
    assert!(pages[0].html.contains("ConsultaPublica"));

    let xml_resp = app
        .get(format!("/erp/financeiro/faturamento/{invoice_id}/nfse/xml"))
        .acting_as(admin)
        .await;
    xml_resp.assert_ok();
    assert!(xml_resp.text().contains("<NFSe "));

    let (_, other_admin) = seeded_firm_and_admin().await?;
    app.get(format!("/erp/financeiro/faturamento/{invoice_id}/nfse/xml"))
        .acting_as(&other_admin)
        .await
        .assert_status(404);
    Ok(())
}

async fn enable_production(firm: &Firm, admin: &User) -> laravel::Result<()> {
    let mut prod = sao_paulo_simples_settings();
    prod.environment = "producao".to_owned();
    prod.confirm_production = true;
    nfse::save_settings(firm, admin, prod).await?;
    Ok(())
}

#[laravel::test]
async fn timeout_enters_incerta_blocks_double_issue_and_resolves_via_query_only(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_production(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    fake.push_emit(Err(NfseTransportError::Timeout));
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(doc.status, "incerta");
    assert!(
        nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake)
            .await
            .is_err()
    );
    assert_eq!(fake.recorded_emits().len(), 1);
    assert!(
        invoicing::cancel(fx.firm.id, fx.invoice_id, "Bloqueado enquanto incerta", fx.admin.id)
            .await
            .is_err()
    );

    let recovered = FakeNfseProvider::sample_authorized(&doc.dps_id, "20260042", laravel::now().timestamp());
    fake.push_query(Ok(QueryDpsOutcome::Found(recovered)));
    app.post(format!("/erp/financeiro/faturamento/{}/nfse/consulta", fx.invoice_id))
        .acting_as(&fx.admin)
        .json(json!({}))
        .await
        .assert_redirect();

    assert_eq!(fake.recorded_queries(), vec![doc.dps_id]);
    let latest = nfse::latest_documents_by_invoice(fx.firm.id).await?;
    assert_eq!(latest[&fx.invoice_id].status, "autorizada");
    assert_eq!(latest[&fx.invoice_id].nfse_number.as_deref(), Some("20260042"));
    Ok(())
}

#[laravel::test]
async fn rejection_shows_pt_br_guidance_and_validate_only_does_not_issue_a_note(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    fake.push_emit(Ok(EmitDpsOutcome::Rejected {
        code: "E0588".to_owned(),
        message: "Retencao nao permitida".to_owned(),
    }));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    let rejected = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(rejected.status, "rejeitada");
    assert_eq!(rejected.rejection_code.as_deref(), Some("E0588"));
    assert!(
        rejected
            .rejection_guidance
            .as_deref()
            .unwrap_or("")
            .contains("ISS fixo")
    );

    let validate_fake = FakeNfseProvider::validate_only("sao_paulo");
    validate_fake.push_emit(Ok(EmitDpsOutcome::ValidatedOnly {
        summary: "Lote validado pela prefeitura sem emissão de nota.".to_owned(),
        raw_xml: "<RetornoEnvioLoteRPS><Sucesso>true</Sucesso></RetornoEnvioLoteRPS>".to_owned(),
    }));
    let tested = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &validate_fake).await?;
    assert_eq!(tested.status, "validada_teste");
    let nsfe_num = db::query!("SELECT nsfe_number FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    assert_eq!(nsfe_num, None);
    assert_eq!(nfse::rotate_encrypted_fields().await?, 0);
    Ok(())
}

#[laravel::test]
async fn not_found_after_timeout_reuses_same_dps_id_and_a_refused_resend_allocates_nothing(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    fake.push_emit(Err(NfseTransportError::Timeout));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    let uncertain = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(uncertain.status, "incerta");

    // 404 NotFound -> active `nao_localizada` state, keeps the EXACT stored signed XML on resend
    fake.push_query(Ok(QueryDpsOutcome::NotFound));
    let not_found = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(not_found.status, "nao_localizada");
    assert_eq!(not_found.rejection_code.as_deref(), Some("NAO_LOCALIZADA"));

    fake.push_emit(Ok(EmitDpsOutcome::Rejected {
        code: "E0588".to_owned(),
        message: "Rejeicao explicita".to_owned(),
    }));
    let resent = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(resent.dps_id, uncertain.dps_id);
    let emits = fake.recorded_emits();
    assert_eq!(
        emits[0].signed_xml, emits[1].signed_xml,
        "H4: resend must send stored XML"
    );

    // The refusal (E0588) says nothing about the first request, so no NEW dps_id may follow (#459)
    assert_eq!(resent.status, "incerta");
    let again = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await;
    assert!(again.is_err());
    assert_eq!(fake.recorded_emits().len(), 2);
    Ok(())
}
