use super::setup;
use app::models::profile::MEMBER_STATUS_ACTIVE;
use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, User};
use app::services::sod::{self, SodRule};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn sod_rules_overrides_and_profile_save_warning(app: Application) -> laravel::Result<()> {
    let (firm_a, firm_b, admin_a, autonomous_a, admin_b, admin_prof, _autonomous_prof) = setup().await?;

    assert_profile_save_warns_and_guards_revision(&app, &firm_a, &admin_a, &autonomous_a, &admin_prof).await?;
    assert_cross_firm_and_non_admin_are_refused(&app, &firm_b, &admin_a, &admin_b).await?;

    // Test every SoD rule enforcement, refusal log, admin relaxation, override_used log, and restoration
    assert_each_sod_rule_refuses_same_user(&firm_a, &admin_a, &autonomous_a).await?;
    relax_rule_and_assert_override_logged(&app, &firm_a, &admin_a).await?;
    assert_relaxed_rule_is_restored(&app, &firm_a, &admin_a).await?;
    assert_secrecy_lift_requires_second_admin(&app, &firm_a, &admin_a, &admin_prof).await?;

    // Suppress unused Contact import warning if unused
    let _ = std::marker::PhantomData::<Contact>;
    Ok(())
}

async fn assert_profile_save_warns_and_guards_revision(
    app: &Application,
    firm_a: &Firm,
    admin_a: &User,
    autonomous_a: &User,
    admin_prof: &Profile,
) -> laravel::Result<()> {
    // Static check at profile-save time warns when Administrator profile holds both sides of SoD pairs
    let auto_m = FirmUser::active_in_firm(autonomous_a.id, firm_a.id).await?.unwrap();
    let res = app
        .patch(format!("/adm/users/{}", auto_m.id))
        .acting_as(admin_a)
        .form([
            ("profile_id", admin_prof.id.to_string()),
            ("revision", auto_m.revision.to_string()),
        ])
        .await;
    res.assert_redirect_to("/adm/users");
    let status_msg = res.session("status").and_then(|v| v.as_str()).expect("status flash");
    assert!(status_msg.contains("Aviso de segregação de funções (SoD)"));

    // Stale-tab revision guard rejects outdated revision
    app.patch(format!("/adm/users/{}", auto_m.id))
        .acting_as(admin_a)
        .form([
            ("profile_id", admin_prof.id.to_string()),
            ("revision", auto_m.revision.to_string()),
        ])
        .await
        .assert_invalid(&["member"]);
    Ok(())
}

async fn assert_cross_firm_and_non_admin_are_refused(
    app: &Application,
    firm_b: &Firm,
    admin_a: &User,
    admin_b: &User,
) -> laravel::Result<()> {
    // Cross-firm 404 & non-admin 403
    let admin_b_m = FirmUser::active_in_firm(admin_b.id, firm_b.id).await?.unwrap();
    app.post(format!("/adm/users/{}/suspender", admin_b_m.id))
        .acting_as(admin_a)
        .form([
            ("revision", admin_b_m.revision.to_string()),
            ("reason", "Cross firm".to_string()),
        ])
        .await
        .assert_not_found();

    let collab = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    app.get("/adm/users/revisao-acessos")
        .acting_as(&collab)
        .await
        .assert_forbidden();
    Ok(())
}

async fn assert_each_sod_rule_refuses_same_user(
    firm_a: &Firm,
    admin_a: &User,
    autonomous_a: &User,
) -> laravel::Result<()> {
    for rule in SodRule::ALL {
        let err = sod::enforce(firm_a.id, admin_a.id, Some(admin_a.id), *rule, "TestSubject", 1).await;
        assert!(err.is_err(), "rule {} should refuse same user", rule.key());
        // Different user succeeds
        sod::enforce(firm_a.id, admin_a.id, Some(autonomous_a.id), *rule, "TestSubject", 1).await?;
    }
    Ok(())
}

async fn relax_rule_and_assert_override_logged(
    app: &Application,
    firm_a: &Firm,
    admin_a: &User,
) -> laravel::Result<()> {
    // Relax one rule via HTTP
    app.post("/adm/users/sod-overrides")
        .acting_as(admin_a)
        .form([
            ("rule_key", "finance_title_settle"),
            ("justification", "Escritório individual com único sócio administrador."),
        ])
        .await
        .assert_redirect_to("/adm/users");

    sod::enforce(
        firm_a.id,
        admin_a.id,
        Some(admin_a.id),
        SodRule::FinanceTitleSettle,
        "FinanceTitle",
        99,
    )
    .await?;

    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm_a.id,
            "action": "sod.override_used",
            "subject_id": 99,
        }),
    )
    .await;
    Ok(())
}

async fn assert_relaxed_rule_is_restored(app: &Application, firm_a: &Firm, admin_a: &User) -> laravel::Result<()> {
    // Restore rule
    app.delete("/adm/users/sod-overrides/finance_title_settle")
        .acting_as(admin_a)
        .await
        .assert_redirect_to("/adm/users");
    assert!(
        sod::enforce(
            firm_a.id,
            admin_a.id,
            Some(admin_a.id),
            SodRule::FinanceTitleSettle,
            "FinanceTitle",
            100,
        )
        .await
        .is_err()
    );
    Ok(())
}

async fn assert_secrecy_lift_requires_second_admin(
    app: &Application,
    firm_a: &Firm,
    admin_a: &User,
    admin_prof: &Profile,
) -> laravel::Result<()> {
    // HTTP SoD check on secrecy lift -> case release (with a second admin present in firm_a)
    let admin_a2 = create!(User::factory() {
        name: "Admin A2",
        email: "admin-a2@gammarogoncalves.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_a.id,
        user_id: admin_a2.id,
        profile_id: admin_prof.id,
        active: true,
        status: MEMBER_STATUS_ACTIVE.to_string(),
    })
    .await?;
    let sealed_case = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Processo Sigiloso SoD",
    })
    .await?;
    let mut sealed_case = sealed_case;
    sealed_case.seal(admin_a.id).await?;
    app.post(format!("/erp/juridico/cases/{}/levantamento-sigilo", sealed_case.id))
        .acting_as(admin_a)
        .form([("lifted_on", "2026-12-01"), ("decision", "Decisão de levantamento")])
        .await
        .assert_redirect();
    // Same admin cannot release without override
    app.post(format!("/erp/juridico/cases/{}/liberacao", sealed_case.id))
        .acting_as(admin_a)
        .form([("confirm", "1")])
        .await
        .assert_invalid(&["sod"]);
    Ok(())
}

#[laravel::test]
async fn access_review_dormant_detection_confirm_and_csv(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, autonomous_a, _admin_b, _admin_prof, _autonomous_prof) = setup().await?;
    let auto_m = FirmUser::active_in_firm(autonomous_a.id, firm_a.id).await?.unwrap();

    // Set autonomous_a last_accessed_at to 100 days ago
    db::query!("UPDATE firm_user SET last_accessed_at = now() - interval '100 days' WHERE id = {auto_m.id}")
        .update()
        .await?;

    let page = app.get("/adm/users/revisao-acessos").acting_as(&admin_a).await;
    page.assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_inertia()
        .component("Erp/Adm/AccessReview")
        .equals("report.dormant_count", 1);

    app.post("/adm/users/revisao-acessos")
        .acting_as(&admin_a)
        .form([("notes", "Revisão trimestral concluída")])
        .await
        .assert_redirect_to("/adm/users/revisao-acessos");

    app.assert_database_has(
        "access_reviews",
        json!({
            "firm_id": firm_a.id,
            "reviewed_by_user_id": admin_a.id,
            "dormant_count": 1,
        }),
    )
    .await;

    assert_review_is_append_only_and_exported(&app, &firm_a, &admin_a).await;
    Ok(())
}

async fn assert_review_is_append_only_and_exported(app: &Application, firm_a: &Firm, admin_a: &User) {
    // Append-only trigger blocks UPDATE/DELETE on access_reviews
    let update_res = db::query!("UPDATE access_reviews SET dormant_count = 0 WHERE firm_id = {firm_a.id}")
        .update()
        .await;
    assert!(update_res.is_err());

    let csv_res = app.get("/adm/users/revisao-acessos.csv").acting_as(admin_a).await;
    csv_res.assert_ok().assert_header("cache-control", "private, no-store");
    assert!(csv_res.text().contains("membro_id,usuario_id,nome,email"));
}

#[laravel::test]
async fn erasure_decision_and_client_funds_no_auth_sod(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, autonomous_a, _admin_b, _admin_prof, _autonomous_prof) = setup().await?;

    let case_id = assert_erasure_decision_requires_second_admin(&app, &firm_a, &admin_a, &autonomous_a).await?;
    assert_erasure_relaxed_override_logged(&app, &firm_a, &admin_a, case_id).await?;

    // ClientFundsRelease SoD when authorization_id is None (via receipt creator)
    let (holding_id, firm_acc_id, dest_id, receipt_id) = create_held_receipt(&firm_a, &admin_a).await?;
    app.post("/erp/financeiro/valores-de-terceiros/prestacoes")
        .acting_as(&admin_a)
        .json(json!({
            "receipt_ids": [receipt_id],
            "fee_cents": "0",
            "tax_cents": "0",
            "holding_account_id": holding_id,
            "firm_account_id": firm_acc_id,
            "destination_account_id": dest_id,
            "transferred_on": "2026-12-02",
            "proof_reference": "TED-001",
            "expense_ids": [],
            "fee_title_ids": [],
        }))
        .await
        .assert_invalid(&["sod"]);

    Ok(())
}

async fn assert_erasure_decision_requires_second_admin(
    app: &Application,
    firm_a: &Firm,
    admin_a: &User,
    autonomous_a: &User,
) -> laravel::Result<i64> {
    // ErasureRequestDecide SoD
    let case_a = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Caso Eliminação SoD",
    })
    .await?;
    app.post(format!("/erp/juridico/cases/{}/pedidos-eliminacao", case_a.id))
        .acting_as(admin_a)
        .form([
            ("received_on", "2026-12-01".to_string()),
            ("requested_by_user_id", admin_a.id.to_string()),
        ])
        .await
        .assert_invalid(&["sod"]);

    app.post(format!("/erp/juridico/cases/{}/pedidos-eliminacao", case_a.id))
        .acting_as(admin_a)
        .form([
            ("received_on", "2026-12-01".to_string()),
            ("requested_by_user_id", autonomous_a.id.to_string()),
        ])
        .await
        .assert_redirect();
    Ok(case_a.id)
}

async fn assert_erasure_relaxed_override_logged(
    app: &Application,
    firm_a: &Firm,
    admin_a: &User,
    case_id: i64,
) -> laravel::Result<()> {
    sod::relax_rule(
        firm_a.id,
        admin_a.id,
        SodRule::ErasureRequestDecide,
        "Escritório individual sem segundo administrador.",
    )
    .await?;
    app.post(format!("/erp/juridico/cases/{case_id}/pedidos-eliminacao"))
        .acting_as(admin_a)
        .form([
            ("received_on", "2026-12-01".to_string()),
            ("requested_by_user_id", admin_a.id.to_string()),
        ])
        .await
        .assert_redirect();
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm_a.id,
            "action": "sod.override_used",
            "subject_id": case_id,
        }),
    )
    .await;
    Ok(())
}

async fn open_account(
    firm_id: i64,
    audit_user_id: i64,
    kind: &'static str,
    name: &'static str,
) -> laravel::Result<i64> {
    app::services::finance::create_account(
        firm_id,
        app::services::finance::NewAccount {
            kind,
            name,
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id,
        },
    )
    .await
}

async fn create_held_receipt(firm_a: &Firm, admin_a: &User) -> laravel::Result<(i64, i64, i64, i64)> {
    let client = create!(Contact::factory() {
        firm_id: firm_a.id,
        contact_type: "client",
        name: "Cliente Valores",
    })
    .await?;
    let admin_m = FirmUser::active_in_firm(admin_a.id, firm_a.id).await?.unwrap();
    let holding_id = open_account(firm_a.id, admin_a.id, "transitoria_terceiros", "Conta Cliente").await?;
    let firm_acc_id = open_account(firm_a.id, admin_a.id, "banco", "Conta Escritório").await?;
    let dest_id = open_account(firm_a.id, admin_a.id, "banco", "Destino").await?;
    let receipt_id = app::services::client_funds::create_receipt(
        firm_a.id,
        app::services::client_funds::NewReceipt {
            contact_id: client.id,
            legal_case_id: None,
            origin: "levantamento",
            gross_cents: 10_000,
            cleared_on: "2026-12-01",
            account_id: holding_id,
            description: "Depósito judicial",
            created_by: admin_m.id,
            audit_user_id: admin_a.id,
        },
    )
    .await?;
    Ok((holding_id, firm_acc_id, dest_id, receipt_id))
}
