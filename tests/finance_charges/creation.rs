use super::*;

#[laravel::test]
async fn boleto_gate_pix_and_sandbox_charges_use_generic_copy_and_enforce_one_active_charge(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, first_token) = connect(firm.id, &admin, membership_id, account_id).await?;
    let reveal_id = payments::regenerate_webhook_token(firm.id, connection_id, admin.id).await?;
    let (rotated_token, _) = payments::consume_secret_reveal(firm.id, admin.id, &reveal_id).await?;
    assert_ne!(first_token, rotated_token);
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    assert!(payments::authenticate_webhook(&public_id, &rotated_token).await.is_ok());
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.payment_connection.token_regenerated' AND subject_id={connection_id}").scalar::<serde_json::Value>().await?, Some(json!({"kind":"webhook_token"})));
    let encrypted_credentials = query!(
        "SELECT credentials_encrypted FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    assert!(!encrypted_credentials.contains("test-only-key-not-a-real-secret"));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_contact_documents WHERE firm_id={firm.id} AND contact_id={contact.id} AND document_encrypted='52998224725'").scalar::<i64>().await?, Some(0));
    assert_eq!(query!("SELECT count(*)::bigint FROM activity_log WHERE firm_id={firm.id} AND metadata::text LIKE '%test-only-key-not-a-real-secret%'").scalar::<i64>().await?, Some(0));
    let fake = payments::FakeProvider::default();

    let boleto = payments::create_charge(firm.id, title_id, "boleto", None, "2027-02-01", &fake, admin.id).await?;
    assert!(
        payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id)
            .await
            .is_err()
    );
    let saved = query!(
        "SELECT generic_description,provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={boleto}"
    )
    .select_one_as::<(String, String)>()
    .await?
    .unwrap();
    assert_eq!(
        saved.0,
        format!("Honorários advocatícios — Título nº {title_id} — Ref. 01/2027")
    );
    assert_eq!(fake.charges.lock().unwrap().len(), 1);
    let request = fake.requests.lock().unwrap()[0].clone();
    assert_eq!(request.description, saved.0);
    assert!(!request.description.contains("descrição interna"));
    assert_eq!(request.payer.document, "52998224725");
    assert_eq!(request.multa_bps, 0);
    assert_eq!(request.interest_monthly_bps, 0);
    let stored_line =
        query!("SELECT payment_line_encrypted FROM finance_charges WHERE firm_id={firm.id} AND id={boleto}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert_eq!(stored_line.as_str(), "fake-identification-field-fake-1");
    assert!(!stored_line.as_str().contains("https://fake.invalid"));
    let private_history = app.get(PAGE).acting_as(&admin).await;
    private_history
        .assert_header("cache-control", "private, no-store")
        .assert_inertia()
        .component("Erp/Finance/Charges")
        .equals("charges.0.payment_line", stored_line.as_str());
    assert!(private_history.assert_inertia().page().encrypt_history);

    payments::cancel_charge(firm.id, boleto, &fake, admin.id).await?;
    assert_eq!(payments::process_pending_cancellations(&fake, 50).await?, 1);
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    app.post(format!("/erp/financeiro/titulos/{title_id}/cobrancas"))
        .acting_as(&admin)
        .json(json!({"kind":"boleto","due_on":"2027-02-01"}))
        .await
        .assert_status(422);
    let pix = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    payments::cancel_charge(firm.id, pix, &fake, admin.id).await?;
    assert_eq!(payments::process_pending_cancellations(&fake, 50).await?, 1);
    app.post("/erp/financeiro/cobrancas/liberacao-boleto")
        .acting_as(&admin)
        .json(json!({
            "provider_confirmed":true,"provider_on":"2027-01-15","provider_reference":"Provider letter #42",
            "settings_verified":true,"settings_on":"2027-01-15","settings_reference":"API settings evidence #43",
            "dashboard_verified":false,"dashboard_on":"2027-01-15","dashboard_reference":"Dashboard evidence #44",
            "serasa_verified":true,"serasa_on":"2027-01-15","serasa_reference":"Serasa evidence #45"
        }))
        .await
        .assert_status(422);
    assert_eq!(
        query!("SELECT boleto_liberado FROM firms WHERE id={firm.id}")
            .scalar::<bool>()
            .await?,
        Some(false)
    );
    app.post("/erp/financeiro/cobrancas/liberacao-boleto")
        .acting_as(&admin)
        .json(json!({
            "provider_confirmed":true,"provider_on":"2027-01-15","provider_reference":"Provider letter #42",
            "settings_verified":true,"settings_on":"2027-01-15","settings_reference":"API settings evidence #43",
            "dashboard_verified":true,"dashboard_on":"2027-01-15","dashboard_reference":"Dashboard evidence #44",
            "serasa_verified":true,"serasa_on":"2027-01-15","serasa_reference":"Serasa evidence #45"
        }))
        .await
        .assert_redirect();
    let released =
        payments::create_charge(firm.id, title_id, "boleto", Some(2_500), "2027-02-01", &fake, admin.id).await?;
    assert_eq!(
        query!("SELECT amount_cents FROM finance_charges WHERE firm_id={firm.id} AND id={released}")
            .scalar::<i64>()
            .await?,
        Some(2_500)
    );
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.charge.created' AND subject_id={released}").scalar::<serde_json::Value>().await?, Some(json!({"kind":"boleto"})));
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.payment_connection.created' AND subject_id={connection_id}").scalar::<serde_json::Value>().await?, Some(json!({"kind":"asaas"})));
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.payment_boleto.released' AND subject_id={firm.id}").scalar::<serde_json::Value>().await?, Some(json!({"kind":"full_provider_safety_attestation"})));
    Ok(())
}

#[laravel::test]
async fn payer_without_document_is_rejected_and_webhook_authentication_is_constant_time_and_deduplicated(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (_, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    assert!(
        payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id)
            .await
            .is_err()
    );
    app.post(format!("/erp/financeiro/titulos/{title_id}/cobrancas"))
        .acting_as(&admin)
        .json(json!({"kind":"pix","due_on":"2027-02-01"}))
        .await
        .assert_status(422);

    let public_id = query!("SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(payments::constant_time_token_eq(&token, &token));
    assert!(!payments::constant_time_token_eq(&token, "wrong-token"));
    let response = app
        .post(format!("/webhooks/pagamentos/asaas/{public_id}"))
        .header("asaas-access-token", "wrong-token")
        .json(json!({"id":"evt-bad","event":"PAYMENT_CONFIRMED"}))
        .await;
    response.assert_status(401);
    let event = json!({"id":"evt-duplicate","event":"PAYMENT_CONFIRMED","payment":{"id":"pay-unknown"}});
    for _ in 0..2 {
        app.post(format!("/webhooks/pagamentos/asaas/{public_id}"))
            .header("asaas-access-token", &token)
            .json(event.clone())
            .await
            .assert_ok();
    }
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-duplicate'").scalar::<i64>().await?, Some(1));
    let oversized = json!({"id":"evt-oversized","event":"PAYMENT_CONFIRMED","padding":"x".repeat(256 * 1024)});
    app.post(format!("/webhooks/pagamentos/asaas/{public_id}"))
        .header("asaas-access-token", &token)
        .json(oversized)
        .await
        .assert_status(413);
    Ok(())
}

#[laravel::test]
async fn alphanumeric_cnpj_is_validated_and_sent_to_the_fake_provider(_: Application) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    assert!(
        payments::save_payer_document(
            firm.id,
            contact.id,
            "cnpj",
            "00.000.000/E08G-12",
            membership_id,
            admin.id,
        )
        .await
        .is_ok()
    );
    assert!(
        payments::save_payer_document(
            firm.id,
            contact.id,
            "cnpj",
            "00.000.000/E08G-13",
            membership_id,
            admin.id,
        )
        .await
        .is_err()
    );
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    assert_eq!(fake.requests.lock().unwrap()[0].payer.document, "00000000E08G12");
    let stored = query!(
        "SELECT document_encrypted FROM finance_contact_documents WHERE firm_id={firm.id} AND contact_id={contact.id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    assert_eq!(stored.as_str(), "00000000E08G12");
    Ok(())
}

#[laravel::test]
async fn foreign_title_connection_charge_and_account_ids_are_not_resolved_across_firms(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, _) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;

    let foreign_firm = create!(Firm::factory() {}).await?;
    let foreign_membership_id = membership(foreign_firm.id, admin.id).await?;
    query!("INSERT INTO finance_categories(firm_id,code,name,nature) SELECT {foreign_firm.id},code,name,nature FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais' ON CONFLICT(firm_id,code) DO NOTHING")
        .insert()
        .await?;
    let foreign_account_id = bank_account(foreign_firm.id, &admin).await?;
    let foreign_contact = payer(foreign_firm.id).await?;
    document(foreign_firm.id, foreign_contact.id, &admin, foreign_membership_id).await?;
    let foreign_title_id = receivable(
        foreign_firm.id,
        &admin,
        foreign_membership_id,
        foreign_contact.id,
        None,
        10_000,
    )
    .await?;
    let foreign_fake = payments::FakeProvider::default();
    let (foreign_connection_id, _) =
        connect(foreign_firm.id, &admin, foreign_membership_id, foreign_account_id).await?;
    let foreign_charge_id = payments::create_charge(
        foreign_firm.id,
        foreign_title_id,
        "pix",
        None,
        "2027-02-01",
        &foreign_fake,
        admin.id,
    )
    .await?;

    app.post(format!("/erp/financeiro/titulos/{foreign_title_id}/cobrancas"))
        .acting_as(&admin)
        .json(json!({"kind":"pix","due_on":"2027-02-01"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/titulos/{foreign_title_id}/cobrancas"))
        .acting_as(&admin)
        .json(json!({"kind":"pix","amount_brl":"not money","due_on":"2027-02-01"}))
        .await
        .assert_status(404);
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    app.post(format!("/erp/financeiro/titulos/{title_id}/cobrancas"))
        .acting_as(&collaborator)
        .json(json!({"kind":"pix","amount_brl":"not money","due_on":"not a date"}))
        .await
        .assert_status(403);
    app.put(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/conta"))
        .acting_as(&collaborator)
        .json(json!({"settlement_account_id":"malformed"}))
        .await
        .assert_status(403);
    app.put(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/conta"))
        .acting_as(&admin)
        .json(json!({"settlement_account_id":"malformed"}))
        .await
        .assert_status(422);
    app.put(format!(
        "/erp/financeiro/cobrancas/conexao/{foreign_connection_id}/conta"
    ))
    .acting_as(&admin)
    .json(json!({"settlement_account_id":"malformed"}))
    .await
    .assert_status(404);
    app.put(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/credenciais"))
        .acting_as(&collaborator)
        .json(json!({"api_key":""}))
        .await
        .assert_status(403);
    app.put(format!(
        "/erp/financeiro/cobrancas/conexao/{foreign_connection_id}/credenciais"
    ))
    .acting_as(&admin)
    .json(json!({"api_key":""}))
    .await
    .assert_status(404);
    app.post(format!("/erp/financeiro/cobrancas/documentos/{}", contact.id))
        .acting_as(&collaborator)
        .json(json!({"document_kind":"","document":null}))
        .await
        .assert_status(403);
    app.post(format!("/erp/financeiro/cobrancas/documentos/{}", foreign_contact.id))
        .acting_as(&admin)
        .json(json!({"document_kind":"","document":null}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/cobrancas/documentos/{}", contact.id))
        .acting_as(&admin)
        .json(json!({"document_kind":"","document":null}))
        .await
        .assert_status(422);
    app.post(format!(
        "/erp/financeiro/cobrancas/conexao/{foreign_connection_id}/desconexao"
    ))
    .acting_as(&admin)
    .await
    .assert_status(404);
    app.post(format!("/erp/financeiro/cobrancas/{foreign_charge_id}/cancelamento"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.put(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/conta"))
        .acting_as(&admin)
        .json(json!({"settlement_account_id":foreign_account_id}))
        .await
        .assert_status(404);
    assert!(
        payments::create_connection(
            firm.id,
            "asaas",
            "sandbox",
            payments::Credentials {
                api_key: "other-test-key".into(),
                environment: "sandbox".into()
            },
            foreign_account_id,
            membership_id,
            admin.id,
        )
        .await
        .is_err()
    );
    assert!(foreign_title_id > 0 && foreign_account_id > 0 && charge_id > 0);
    Ok(())
}
