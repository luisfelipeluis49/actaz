//! HTTP feature, firm e-CNPJ custody, timeout idempotency, cancellation coordination,
//! validate-only mode, key rotation, and member-removal tests for NFS-e (#439, ADR 0086).

use std::sync::Arc;

use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::services::certificates::SecretBytes;
use app::services::nfse::routing::IBGE_SAO_PAULO;
use app::services::nfse::{
    self, EmitDpsOutcome, EnrollFirmCertInput, FakeNfseProvider, NfseTransportError, QueryDpsOutcome,
    UpdateNfseSettingsInput, install_test_provider_for_firm,
};
use app::services::{invoicing, member_removal, payments, timesheets};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use crate::common::certs::{TaxIdExt, TestCertSpec, generate_ecnpj_pfx, generate_pfx};
use crate::common::finance;

const TEST_CNPJ: &str = "11222333000181";
const TAKER_CNPJ: &str = "19131243000197";

struct NfseFixture {
    firm: Firm,
    admin: User,
    invoice_id: i64,
    cert_id: i64,
}

async fn seeded_firm_and_admin() -> laravel::Result<(Firm, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = finance::user("admin").await?;
    Ok((firm, admin))
}

async fn create_other_firm_admin() -> laravel::Result<(Firm, User)> {
    let firm = create!(Firm::factory() {}).await?;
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

async fn emit_test_invoice(firm_id: i64, admin_id: i64) -> laravel::Result<i64> {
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
    let desc = timesheets::encrypt_description("Honorarios advocaticios")?;
    let entry_id = db::query!(
        "INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
         VALUES ({firm_id},{member_id},{case.id},'2026-12-05',60,{desc},true,'aprovado',100000,'associado_pleno') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("time entry");
    let category_id = finance::category(firm_id, "honorarios_contratuais").await?;
    let draft_id = invoicing::create_draft(
        firm_id,
        client.id,
        &[entry_id],
        "2026-12-01",
        false,
        None,
        None,
        admin_id,
    )
    .await?;
    invoicing::emit(firm_id, draft_id, category_id, "2026-12-30", "2026-12-22", admin_id).await?;
    Ok(draft_id)
}

fn sao_paulo_simples_settings() -> UpdateNfseSettingsInput {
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
        iss_rate_bps: Some(0),
        dps_series: Some("00001".to_owned()),
    }
}

async fn setup_sao_paulo_simples_firm_and_emitted_invoice() -> laravel::Result<NfseFixture> {
    let (firm, admin) = seeded_firm_and_admin().await?;
    let invoice_id = emit_test_invoice(firm.id, admin.id).await?;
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
    let (other_firm, other_admin) = create_other_firm_admin().await?;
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
    prod_err.assert_status(422);
    Ok(())
}

#[laravel::test]
async fn human_issuance_renders_danfse_enforces_tenant_404_and_coordinates_cancellation(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    assert_preview_ready(&app, &fx.admin, fx.invoice_id).await;

    app.post(format!("/erp/financeiro/faturamento/{}/nfse/emissao", fx.invoice_id))
        .acting_as(&fx.admin)
        .json(json!({}))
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

async fn assert_preview_ready(app: &Application, admin: &User, invoice_id: i64) {
    let prev = app
        .get(format!("/erp/financeiro/faturamento/{invoice_id}/nfse/previa"))
        .acting_as(admin)
        .await;
    prev.assert_ok();
    let prev_json: serde_json::Value = prev.json();
    assert_eq!(prev_json["can_issue"], json!(true));
    assert_eq!(prev_json["provider_code"], json!("sefin_nacional"));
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
    assert!(pages[0].html.contains("NFS-e SEM VALIDADE JURÍDICA"));
    assert!(pages[0].html.contains("ConsultaPublica"));

    let xml_resp = app
        .get(format!("/erp/financeiro/faturamento/{invoice_id}/nfse/xml"))
        .acting_as(admin)
        .await;
    xml_resp.assert_ok();
    assert!(xml_resp.text().contains("<NFSe "));

    let (_, other_admin) = create_other_firm_admin().await?;
    app.get(format!("/erp/financeiro/faturamento/{invoice_id}/nfse/xml"))
        .acting_as(&other_admin)
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn timeout_enters_incerta_blocks_double_issue_and_resolves_via_query_only(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    fake.push_emit(Err(NfseTransportError::Timeout));
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));

    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &fake).await?;
    assert_eq!(doc.status, "incerta");
    assert!(
        nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &fake)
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
    let rejected = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &fake).await?;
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
    let tested = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &validate_fake).await?;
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
async fn not_found_after_timeout_reuses_same_dps_id_while_explicit_rejection_allocates_new(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    fake.push_emit(Err(NfseTransportError::Timeout));
    let uncertain = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &fake).await?;
    assert_eq!(uncertain.status, "incerta");

    // 404 NotFound -> transitions to NAO_LOCALIZADA and keeps the SAME dps_id on retry
    fake.push_query(Ok(QueryDpsOutcome::NotFound));
    let not_found = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin, &fake).await?;
    assert_eq!(not_found.rejection_code.as_deref(), Some("NAO_LOCALIZADA"));

    fake.push_emit(Ok(EmitDpsOutcome::Rejected {
        code: "E0588".to_owned(),
        message: "Rejeicao explicita".to_owned(),
    }));
    let resent = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &fake).await?;
    assert_eq!(
        resent.dps_id, uncertain.dps_id,
        "404 retry MUST reuse the exact same dps_id"
    );

    // Explicit rejection (E0588) -> next retry allocates a NEW dps_id
    let authorized = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &fake).await?;
    assert_eq!(authorized.status, "autorizada");
    assert_ne!(
        authorized.dps_id, uncertain.dps_id,
        "explicit rejection MUST allocate a new dps_id"
    );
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
