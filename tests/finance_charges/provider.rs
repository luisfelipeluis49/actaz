use super::*;

#[laravel::test]
async fn asaas_requests_use_https_explicit_zero_fees_and_no_protest_fields_with_sanitized_transport_errors(
    _: Application,
) -> laravel::Result<()> {
    let http = client::fake()
        .with("*asaas.com/v3/*", |request: &client::Request| {
            let url = request.url();
            if url.ends_with("/customers") {
                json!({"id":"customer-41"})
            } else if url.ends_with("/payments/charge-41/identificationField") {
                json!({"identificationField":"00190.00009 01234.567890 12345.678901 2 12340000010000"})
            } else if url.ends_with("/payments/charge-41") {
                json!({"id":"charge-41","value":100.00,"externalReference":"actaz-finance-charge-41","bankSlipUrl":"https://boleto.example.invalid/charge-41"})
            } else if url.ends_with("/payments") {
                json!({"id":"charge-41","value":100.00,"externalReference":"actaz-finance-charge-41"})
            } else if url.ends_with("/wallets/") {
                json!({"walletId":"wallet-fake-41"})
            } else {
                json!({"status":"ACTIVE"})
            }
        })
        .prevent_stray_requests();
    let provider = payments::AsaasProvider;
    let mut charge = payments::NewCharge {
        local_charge_id: 41,
        external_reference: "actaz-finance-charge-41".into(),
        title_id: 12,
        amount_cents: 10_000,
        due_on: "2027-02-01".into(),
        kind: "boleto".into(),
        description: "Honorários advocatícios — Título nº 12 — Ref. 01/2027".into(),
        multa_bps: 250,
        interest_monthly_bps: 125,
        payer: payments::Payer {
            name: "Pagador de teste".into(),
            document: "52998224725".into(),
        },
    };
    for environment in ["sandbox", "producao"] {
        let credentials = payments::Credentials {
            api_key: "test-api-key-only".into(),
            environment: environment.into(),
        };
        let created = payments::PaymentProvider::create_charge(&provider, &credentials, &charge).await?;
        assert_eq!(created.id, "charge-41");
        let (url, line) =
            payments::PaymentProvider::payment_instructions(&provider, &credentials, "charge-41", "boleto").await?;
        assert_eq!(url.as_deref(), Some("https://boleto.example.invalid/charge-41"));
        assert_eq!(
            line.as_deref(),
            Some("00190.00009 01234.567890 12345.678901 2 12340000010000")
        );
        let identity = payments::PaymentProvider::account_identity(&provider, &credentials).await?;
        assert_eq!(identity, "wallet-fake-41");
        assert!(payments::PaymentProvider::validate(&provider, &credentials, environment).await?);
        let base = if environment == "sandbox" {
            "https://api-sandbox.asaas.com/v3"
        } else {
            "https://api.asaas.com/v3"
        };
        http.assert_sent(|request| request.url().starts_with(base));
        http.assert_sent(|request| {
            request.url() == format!("{base}/payments")
                && request.data()["externalReference"] == charge.external_reference
                && request.data()["fine"]["value"].as_f64() == Some(2.5)
                && request.data()["interest"]["value"].as_f64() == Some(1.25)
                && request.data().get("protest").is_none()
                && request.data().get("negativation").is_none()
        });
        charge.local_charge_id += 1;
    }
    for environment in ["sandbox", "producao"] {
        let credentials = payments::Credentials {
            api_key: "test-api-key-only".into(),
            environment: environment.into(),
        };
        let mut zero_fees = charge.clone();
        zero_fees.external_reference = "actaz-finance-charge-zero-fees".into();
        zero_fees.multa_bps = 0;
        zero_fees.interest_monthly_bps = 0;
        let _ = payments::PaymentProvider::create_charge(&provider, &credentials, &zero_fees).await?;
    }
    http.assert_sent(|request| {
        request.url().ends_with("/payments")
            && request.data()["fine"]["value"].as_f64() == Some(0.0)
            && request.data()["interest"]["value"].as_f64() == Some(0.0)
            && request.data().get("protest").is_none()
            && request.data().get("negativation").is_none()
    });
    http.assert_sent_count(16);
    drop(http);

    let offline = client::fake()
        .with("*asaas.com/v3/customers", client::failed_connection())
        .prevent_stray_requests();
    for environment in ["sandbox", "producao"] {
        let credentials = payments::Credentials {
            api_key: "test-api-key-only".into(),
            environment: environment.into(),
        };
        let error = match payments::PaymentProvider::create_charge(&provider, &credentials, &charge).await {
            Ok(_) => panic!("failed provider connection must be sanitized as an error"),
            Err(error) => error,
        };
        assert!(!error.to_string().contains("test-api-key-only"));
        assert!(!error.to_string().contains("52998224725"));
    }
    offline.assert_sent_count(2);
    Ok(())
}

#[laravel::test]
async fn sandbox_received_events_are_simulated_without_settlement_or_ledger_entries(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let provider_charge_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    payments::receive_webhook(&connection, json!({"id":"evt-sandbox-received","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    payments::receive_webhook(&connection, json!({"id":"evt-sandbox-confirmed-after-received","event":"PAYMENT_CONFIRMED","payment":{"id":provider_charge_id}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pago_simulado")
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    assert_eq!(
        query!("SELECT count(*)::bigint FROM finance_entries WHERE firm_id={firm.id} AND account_id={account_id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn provider_identity_rotation_waits_for_final_charges_and_resets_boleto_release(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, _) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    *fake.account_identity.lock().unwrap() = "wallet-original".into();
    assert!(payments::validate_connection(firm.id, connection_id, &fake).await?);
    assert_eq!(query!("SELECT provider_account_id FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}").scalar::<String>().await?.as_deref(), Some("wallet-original"));
    payments::record_boleto_attestations(
        firm.id,
        payments::BoletoAttestations {
            provider_confirmed: true,
            provider_on: "2027-01-15",
            provider_reference: "written confirmation",
            settings_verified: true,
            settings_on: "2027-01-15",
            settings_reference: "api settings checked",
            dashboard_verified: true,
            dashboard_on: "2027-01-15",
            dashboard_reference: "dashboard disabled",
            serasa_verified: true,
            serasa_on: "2027-01-15",
            serasa_reference: "Serasa unavailable",
        },
        admin.id,
    )
    .await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let new_credentials = payments::Credentials {
        api_key: "test-new-account-key".into(),
        environment: "producao".into(),
    };
    *fake.account_identity.lock().unwrap() = "wallet-different".into();
    let new_identity = payments::PaymentProvider::account_identity(&fake, &new_credentials).await?;
    assert!(
        payments::rotate_connection_credentials(
            firm.id,
            connection_id,
            new_credentials.clone(),
            &new_identity,
            admin.id
        )
        .await
        .is_err()
    );
    assert_eq!(query!("SELECT provider_account_id FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}").scalar::<String>().await?.as_deref(), Some("wallet-original"));

    payments::cancel_charge(firm.id, charge_id, &fake, admin.id).await?;
    assert_eq!(payments::process_pending_cancellations(&fake, 50).await?, 1);
    let reveal_id =
        payments::rotate_connection_credentials(firm.id, connection_id, new_credentials, &new_identity, admin.id)
            .await?;
    let (new_token, _) = payments::consume_secret_reveal(firm.id, admin.id, &reveal_id).await?;
    assert!(!new_token.is_empty());
    assert_eq!(query!("SELECT provider_account_id FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}").scalar::<String>().await?.as_deref(), Some("wallet-different"));
    assert_eq!(
        query!("SELECT boleto_liberado FROM firms WHERE id={firm.id}")
            .scalar::<bool>()
            .await?,
        Some(false)
    );
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.payment_connection.rotated' AND subject_id={connection_id}").scalar::<serde_json::Value>().await?, Some(json!({"provider":"asaas","account_changed":true})));
    Ok(())
}

#[laravel::test]
async fn webhook_secret_reveal_is_one_time_expiring_actor_bound_and_never_flashed(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let response = app.post("/erp/financeiro/cobrancas/conexao")
        .acting_as(&admin)
        .json(json!({"provider":"asaas","environment":"sandbox","api_key":"secret-test-value-only","settlement_account_id":account_id}))
        .await;
    response.assert_redirect();
    let location = response.header("location").unwrap_or_default().to_owned();
    assert!(location.contains("/erp/financeiro/cobrancas/segredo/"));
    assert!(!location.contains("secret-test-value-only"));
    assert!(response.session("api_key").is_none());
    assert!(response.session("webhook_token").is_none());
    let reveal_id = location.rsplit('/').next().unwrap_or_default().to_owned();

    let other = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let administrator_profile = query!("SELECT id FROM profiles WHERE name='Administrator'")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("UPDATE firm_user SET profile_id={administrator_profile} WHERE firm_id={firm.id} AND user_id={other.id}")
        .update()
        .await?;
    app.get(format!("/erp/financeiro/cobrancas/segredo/{reveal_id}"))
        .acting_as(&other)
        .await
        .assert_status(404);
    let reveal = app
        .get(format!("/erp/financeiro/cobrancas/segredo/{reveal_id}"))
        .acting_as(&admin)
        .await;
    reveal.assert_header("cache-control", "private, no-store");
    let page = reveal.assert_inertia();
    page.component("Erp/Finance/WebhookToken");
    let token = page.prop("token").and_then(serde_json::Value::as_str).unwrap();
    assert!(!token.is_empty());
    assert!(page.page().encrypt_history);
    assert!(reveal.session("token").is_none());
    assert!(reveal.session("webhook_token").is_none());
    app.get(format!("/erp/financeiro/cobrancas/segredo/{reveal_id}"))
        .acting_as(&admin)
        .await
        .assert_status(404);

    let connection_id = query!("SELECT id FROM payment_provider_connections WHERE firm_id={firm.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let expires_id = payments::regenerate_webhook_token(firm.id, connection_id, admin.id).await?;
    query!("UPDATE payment_secret_reveals SET expires_at=now()-interval '1 minute' WHERE id={expires_id}::uuid")
        .update()
        .await?;
    app.get(format!("/erp/financeiro/cobrancas/segredo/{expires_id}"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    Ok(())
}
