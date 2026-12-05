use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::seeders;
use app::services::{contact_merge, crm_retention, finance, payments};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const PAGE: &str = "/erp/financeiro/cobrancas";
const PREVIOUS_KEY: &str = "fin-prev-key-1234567890123456789";

async fn setup(app: &Application) -> laravel::Result<(Firm, User, i64)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let membership = FirmUser::active_in_firm(admin.id, firm.id).await?.unwrap();
    Ok((firm, admin, membership.id))
}

async fn bank_account(firm_id: i64, user: &User) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta de recebimentos",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: user.id,
        },
    )
    .await
}

async fn payer(firm_id: i64) -> laravel::Result<Contact> {
    create!(Contact::factory() {
        firm_id,
        contact_type: "client",
        name: "Cliente de honorários",
    })
    .await
}

async fn membership(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    query!("INSERT INTO firm_user (firm_id,user_id,profile_id,active) SELECT {firm_id},{user_id},id,true FROM profiles WHERE name='Administrator' RETURNING id")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn receivable(
    firm_id: i64,
    user: &User,
    membership_id: i64,
    contact_id: i64,
    legal_case_id: Option<i64>,
    amount_cents: i64,
) -> laravel::Result<i64> {
    let category_id =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    Ok(finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind: "receber",
            category_id,
            default_account_id: None,
            contact_id: Some(contact_id),
            legal_case_id,
            description: "Honorários contratuais — descrição interna",
            document_number: None,
            issued_on: "2027-01-01",
            due_on: "2027-02-01",
            competence_month: "2027-01-01",
            amount_cents,
            installments: 1,
            created_by: membership_id,
            audit_user_id: user.id,
        },
    )
    .await?[0])
}

async fn connect(firm_id: i64, user: &User, membership_id: i64, account_id: i64) -> laravel::Result<(i64, String)> {
    let (connection_id, reveal_id) = payments::create_connection(
        firm_id,
        "asaas",
        "sandbox",
        payments::Credentials {
            api_key: "test-only-key-not-a-real-secret".into(),
            environment: "sandbox".into(),
        },
        account_id,
        membership_id,
        user.id,
    )
    .await?;
    let (token, _) = payments::consume_secret_reveal(firm_id, user.id, &reveal_id).await?;
    Ok((connection_id, token))
}

async fn document(firm_id: i64, contact_id: i64, user: &User, membership_id: i64) -> laravel::Result<()> {
    payments::save_payer_document(firm_id, contact_id, "cpf", "529.982.247-25", membership_id, user.id).await
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

#[laravel::test]
async fn boleto_gate_pix_and_sandbox_charges_use_generic_copy_and_enforce_one_active_charge(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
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
    let (firm, admin, membership_id) = setup(&app).await?;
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
async fn alphanumeric_cnpj_is_validated_and_sent_to_the_fake_provider(app: Application) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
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
    let (firm, admin, membership_id) = setup(&app).await?;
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

#[laravel::test]
async fn received_payment_settles_once_with_a_separate_bank_fee_and_confirmed_is_not_settlement(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!("UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}").update().await?;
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
    let token_header = token.as_str();
    let confirmed = json!({"id":"evt-confirmed","event":"PAYMENT_CONFIRMED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}});
    payments::receive_webhook(
        &payments::authenticate_webhook(&public_id, token_header).await?,
        confirmed,
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("confirmado")
    );

    fake.charges.lock().unwrap()[0].status = "RECEIVED".into();
    fake.charges.lock().unwrap()[0].currency = "BRL".into();
    fake.charges.lock().unwrap()[0].net_cents = Some(9_950);
    fake.charges.lock().unwrap()[0].payment_id = Some("pay-received-1".into());
    fake.charges.lock().unwrap()[0].paid_on = Some("2027-01-20".into());
    let received = json!({"id":"evt-received","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}});
    payments::receive_webhook(
        &payments::authenticate_webhook(&public_id, token_header).await?,
        received.clone(),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    payments::receive_webhook(
        &payments::authenticate_webhook(&public_id, token_header).await?,
        received,
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;

    let inbox_result = query!("SELECT status,last_error_code FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-received'")
        .select_one_as::<(String, Option<String>)>()
        .await?
        .unwrap();
    assert_eq!(inbox_result.0, "processado", "webhook result: {:?}", inbox_result.1);
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(1));
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(2)
    );
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm.id} AND s.charge_id={charge_id} AND s.kind='fee'").scalar::<i64>().await?, Some(50));
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-received'").scalar::<i64>().await?, Some(1));
    Ok(())
}

#[laravel::test]
async fn received_cash_is_ignored_amount_mismatch_becomes_error_and_refund_creates_manual_review_task(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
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
    payments::receive_webhook(
        &connection,
        json!({"id":"evt-cash","event":"PAYMENT_RECEIVED_IN_CASH","payment":{"id":"pay-unmapped"}}),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-cash'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("ignorado")
    );

    query!("UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}").update().await?;
    fake.charges.lock().unwrap()[0].status = "RECEIVED".into();
    fake.charges.lock().unwrap()[0].amount_cents = 10_000;
    fake.charges.lock().unwrap()[0].net_cents = Some(10_000);
    fake.charges.lock().unwrap()[0].payment_id = Some("pay-mismatch".into());
    fake.charges.lock().unwrap()[0].paid_on = Some("2027-01-20".into());
    payments::receive_webhook(&connection, json!({"id":"evt-mismatch","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":99.99,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-mismatch'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("erro")
    );
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );

    payments::receive_webhook(
        &connection,
        json!({"id":"evt-wrong-firm","event":"PAYMENT_RECEIVED","payment":{"id":"charge-from-another-firm","value":100.00,"currency":"BRL"}}),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!(
            "SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-wrong-firm'"
        )
        .scalar::<String>()
        .await?
        .as_deref(),
        Some("erro")
    );
    assert_eq!(
        query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-wrong-firm'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("wrong_firm")
    );

    payments::receive_webhook(
        &connection,
        json!({"id":"evt-refund","event":"PAYMENT_REFUNDED","payment":{"id":provider_charge_id}}),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("refundado")
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={firm.id} AND title='Revisar estorno de cobrança recebida'").scalar::<i64>().await?, Some(1));
    assert_eq!(
        query!(
            "SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn retryable_provider_errors_stop_after_eight_attempts_and_charge_props_never_expose_credentials(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, _) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!("UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}").update().await?;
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
    let connection = payments::authenticate_webhook(&public_id, "").await;
    assert!(connection.is_err());
    let authenticated = query!("SELECT webhook_token_encrypted FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}").scalar::<Encrypted<String>>().await?.unwrap();
    payments::receive_webhook(&payments::authenticate_webhook(&public_id, authenticated.as_str()).await?, json!({"id":"evt-retry","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    *fake.get_failures_remaining.lock().unwrap() = 8;
    for _ in 0..8 {
        payments::process_webhook_inbox(&fake, 50).await?;
        query!("UPDATE payment_webhook_inbox SET next_attempt_at=now() WHERE firm_id={firm.id} AND provider_event_id='evt-retry'").update().await?;
    }
    assert_eq!(
        query!("SELECT attempts FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-retry'")
            .scalar::<i16>()
            .await?,
        Some(8)
    );
    assert_eq!(
        query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-retry'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("erro")
    );

    app.get(PAGE)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("Erp/Finance/Charges")
        .missing("connection.credentials_encrypted")
        .missing("connection.webhook_token_encrypted");
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn sealed_key_rotation_rewraps_provider_credentials_webhook_token_payer_and_payment_payload(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let previous = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let credential_text = serde_json::to_string(&payments::Credentials {
        api_key: "rotated-secret".into(),
        environment: "sandbox".into(),
    })?;
    let old_credentials = previous.encrypt_string(&credential_text)?;
    let old_token = previous.encrypt_string(&token)?;
    let old_document = previous.encrypt_string("52998224725")?;
    let old_payload = previous.encrypt_string("pix-copy-paste-private")?;
    query!("UPDATE payment_provider_connections SET credentials_encrypted={old_credentials},webhook_token_encrypted={old_token} WHERE firm_id={firm.id} AND id={connection_id}").update().await?;
    query!("UPDATE finance_contact_documents SET document_encrypted={old_document} WHERE firm_id={firm.id} AND contact_id={contact.id}").update().await?;
    query!(
        "UPDATE finance_charges SET payment_payload_encrypted={old_payload} WHERE firm_id={firm.id} AND id={charge_id}"
    )
    .update()
    .await?;
    let old_inbox = previous.encrypt_string("{\"id\":\"rotation-event\"}")?;
    query!("INSERT INTO payment_webhook_inbox(firm_id,connection_id,provider,provider_event_id,payload_encrypted) VALUES({firm.id},{connection_id},'asaas','rotation-event',{old_inbox})").insert().await?;

    app.command("sealed:rotate-keys").await.assert_successful();
    let credentials = query!(
        "SELECT credentials_encrypted FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let new_token = query!("SELECT webhook_token_encrypted FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}").scalar::<Encrypted<String>>().await?.unwrap();
    let new_document = query!(
        "SELECT document_encrypted FROM finance_contact_documents WHERE firm_id={firm.id} AND contact_id={contact.id}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    let new_payload =
        query!("SELECT payment_payload_encrypted FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    let new_inbox = query!("SELECT payload_encrypted FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='rotation-event'").scalar::<Encrypted<String>>().await?.unwrap();
    assert_eq!(
        serde_json::from_str::<payments::Credentials>(credentials.as_str())?.api_key,
        "rotated-secret"
    );
    assert_eq!(new_token.as_str(), token);
    assert_eq!(new_document.as_str(), "52998224725");
    assert_eq!(new_payload.as_str(), "pix-copy-paste-private");
    assert_eq!(new_inbox.as_str(), "{\"id\":\"rotation-event\"}");
    assert!(
        !credentials.uses_previous_key()
            && !new_token.uses_previous_key()
            && !new_document.uses_previous_key()
            && !new_payload.uses_previous_key()
            && !new_inbox.uses_previous_key()
    );
    Ok(())
}

#[laravel::test]
async fn sealed_case_title_never_enters_payer_visible_description_and_finance_policy_is_required(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let mut sealed = create!(LegalCase::factory() { firm_id: firm.id, title: "Ação trabalhista sigilosa" }).await?;
    sealed
        .write_text(
            app::models::legal_case::CaseText {
                title: "Ação trabalhista sigilosa".into(),
                case_number: Some("0001234-56.2026.8.26.0100".into()),
                subject: Some("Fato confidencial".into()),
                opposing_party: Some("Parte adversa".into()),
                description: Some("Estratégia reservada".into()),
            },
            false,
        )
        .await?;
    sealed.seal(admin.id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, Some(sealed.id), 10_000).await?;
    let (_, _) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let description =
        query!("SELECT generic_description FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!description.contains("0001234-56"));
    assert!(!description.contains("Parte adversa"));
    assert!(!description.contains("confidencial"));
    assert!(!description.contains("Estratégia"));
    assert!(description.starts_with("Honorários advocatícios — Título nº"));
    app.get(PAGE)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("Erp/Finance/Charges")
        .missing("connection.credentials_encrypted");
    let viewer = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    app.get(PAGE).acting_as(&viewer).await.assert_status(403);
    Ok(())
}
