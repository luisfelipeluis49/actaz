use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::seeders;
use app::services::{contact_merge, crm_retention, finance, payments};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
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

fn mark_provider_paid(fake: &payments::FakeProvider, provider_charge_id: &str, payment_id: &str, net_cents: i64) {
    let mut charges = fake.charges.lock().unwrap();
    let charge = charges
        .iter_mut()
        .find(|charge| charge.id == provider_charge_id)
        .expect("fake charge exists");
    charge.status = "RECEIVED".into();
    charge.net_cents = Some(net_cents);
    charge.payment_id = Some(payment_id.to_owned());
    charge.paid_on = Some("2027-01-20".into());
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
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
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
    let settlement_id = query!("SELECT s.id FROM finance_title_settlements s JOIN finance_charge_settlements cs ON cs.firm_id=s.firm_id AND cs.entry_id=s.entry_id WHERE s.firm_id={firm.id} AND s.title_id={title_id} AND cs.kind='receipt'")
        .scalar::<i64>().await?.expect("provider title settlement");
    assert_eq!(
        finance::undo_title_settlement(firm.id, settlement_id, membership_id, admin.id, "2027-01-21")
            .await
            .unwrap_err()
            .status(),
        422
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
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
    payments::receive_webhook(
        &connection,
        json!({"id":"evt-billing-cash","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"billingType":"RECEIVED_IN_CASH","value":100.00,"currency":"BRL"}}),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!(
            "SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-billing-cash'"
        )
        .scalar::<String>()
        .await?
        .as_deref(),
        Some("ignorado")
    );

    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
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

    // A matching callback amount is still rejected if the provider re-fetch differs.
    fake.charges.lock().unwrap()[0].amount_cents = 9_999;
    payments::receive_webhook(&connection, json!({"id":"evt-provider-amount","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-provider-amount'").scalar::<String>().await?.as_deref(), Some("amount_mismatch"));
    fake.charges.lock().unwrap()[0].amount_cents = 10_000;
    fake.charges.lock().unwrap()[0].currency = "USD".into();
    payments::receive_webhook(&connection, json!({"id":"evt-provider-currency","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-provider-currency'").scalar::<String>().await?.as_deref(), Some("currency_mismatch"));
    fake.charges.lock().unwrap()[0].currency = "BRL".into();
    query!(
        "UPDATE finance_charges SET provider_charge_id={provider_charge_id} WHERE firm_id={firm.id} AND id={charge_id}"
    )
    .update()
    .await?;
    let wrong_id = "provider-id-not-matching".to_owned();
    query!("UPDATE finance_charges SET provider_charge_id={wrong_id} WHERE firm_id={firm.id} AND id={charge_id}")
        .update()
        .await?;
    payments::receive_webhook(&connection, json!({"id":"evt-provider-id","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"externalReference":format!("actaz-finance-charge-{charge_id}"),"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT last_error_code FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-provider-id'").scalar::<String>().await?.as_deref(), Some("amount_mismatch"));
    query!(
        "UPDATE finance_charges SET provider_charge_id={provider_charge_id} WHERE firm_id={firm.id} AND id={charge_id}"
    )
    .update()
    .await?;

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
    for (event_id, event) in [
        ("evt-partial-refund", "PAYMENT_PARTIALLY_REFUNDED"),
        ("evt-chargeback", "PAYMENT_CHARGEBACK_REQUESTED"),
        ("evt-chargeback-dispute", "PAYMENT_CHARGEBACK_DISPUTE"),
    ] {
        payments::receive_webhook(
            &connection,
            json!({"id":event_id,"event":event,"payment":{"id":provider_charge_id}}),
        )
        .await?;
        payments::process_webhook_inbox(&fake, 50).await?;
    }
    payments::receive_webhook(&connection, json!({"id":"evt-partial-refund-duplicate","event":"PAYMENT_PARTIALLY_REFUNDED","payment":{"id":provider_charge_id}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={firm.id} AND charge_id={charge_id}")
            .scalar::<i64>()
            .await?,
        Some(4)
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={firm.id} AND title='Revisar estorno de cobrança recebida'").scalar::<i64>().await?, Some(4));
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={firm.id} AND charge_id={charge_id} AND task_kind='PAYMENT_PARTIALLY_REFUNDED'").scalar::<i64>().await?, Some(1));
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
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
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
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let viewer_profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={viewer.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("INSERT INTO profile_permission(profile_id,permission_id) SELECT {viewer_profile},id FROM permissions WHERE key IN ('finance.view','finance.manage') ON CONFLICT DO NOTHING").insert().await?;
    query!("DELETE FROM profile_permission WHERE profile_id={viewer_profile} AND permission_id=(SELECT id FROM permissions WHERE key='law.cases.all.view')").delete().await?;
    query!("DELETE FROM case_members WHERE firm_id={firm.id} AND legal_case_id={sealed.id} AND user_id={viewer.id}")
        .delete()
        .await?;
    let hidden_page = app.get(PAGE).acting_as(&viewer).await;
    hidden_page
        .assert_header("cache-control", "private, no-store")
        .assert_ok()
        .assert_inertia()
        .missing("charges.0");
    app.post(format!("/erp/financeiro/titulos/{title_id}/cobrancas"))
        .acting_as(&viewer)
        .json(json!({"kind":"pix","due_on":"2027-02-01"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/cobrancas/{charge_id}/cancelamento"))
        .acting_as(&viewer)
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn provider_creation_recovers_after_qr_timeout_and_webhook_matches_external_reference(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();
    *fake.get_failures_remaining.lock().unwrap() = 1;

    assert!(
        payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id)
            .await
            .is_err()
    );
    let row = query!("SELECT id,provider_charge_id,status,external_reference FROM finance_charges WHERE firm_id={firm.id} AND title_id={title_id}")
        .select_one_as::<(i64, Option<String>, String, String)>()
        .await?
        .unwrap();
    assert!(
        row.1.is_some(),
        "provider id commits before retryable Pix instruction retrieval"
    );
    assert_eq!(row.2, "aguardando_dados");
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    assert_eq!(charge_id, row.0);
    assert_eq!(
        fake.charges.lock().unwrap().len(),
        1,
        "retry must not create a second provider charge"
    );
    assert_eq!(fake.requests.lock().unwrap()[0].external_reference, row.3);

    let provider_charge_id = row.1.unwrap();
    {
        let mut charges = fake.charges.lock().unwrap();
        charges[0].status = "RECEIVED".into();
        charges[0].net_cents = Some(9_900);
        charges[0].payment_id = Some(provider_charge_id.clone());
        charges[0].paid_on = Some("2027-01-20".into());
    }
    // Simulate the callback arriving before the create worker's provider-id commit.
    query!("UPDATE finance_charges SET provider_charge_id=NULL,status='criando',provider_creation_lease_until=now()+interval '10 minutes' WHERE firm_id={firm.id} AND id={charge_id}")
        .update()
        .await?;
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    payments::receive_webhook(
        &connection,
        json!({
            "id":"evt-confirmed-before-provider-id","event":"PAYMENT_CONFIRMED",
            "payment":{"id":provider_charge_id,"externalReference":row.3}
        }),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some(provider_charge_id.as_str()),
        "a confirmed callback persists the provider id before the create worker retries"
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(0));
    assert_eq!(
        payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?,
        charge_id
    );
    assert_eq!(
        fake.charges.lock().unwrap().len(),
        1,
        "retry after a pre-commit webhook reuses the remote charge"
    );
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("confirmado"),
        "a retry must not downgrade a confirmed callback"
    );
    query!("UPDATE finance_charges SET provider_charge_id=NULL WHERE firm_id={firm.id} AND id={charge_id}")
        .update()
        .await?;
    payments::receive_webhook(
        &connection,
        json!({
            "id":"evt-before-provider-id","event":"PAYMENT_RECEIVED",
            "payment":{"id":provider_charge_id,"externalReference":row.3,"value":100.00,"currency":"BRL"}
        }),
    )
    .await?;
    let (one, two) = tokio::join!(
        payments::process_webhook_inbox(&fake, 50),
        payments::process_webhook_inbox(&fake, 50),
    );
    one?;
    two?;
    assert_eq!(query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-before-provider-id'").scalar::<String>().await?.as_deref(), Some("processado"));
    assert_eq!(
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some(provider_charge_id.as_str())
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(1));

    payments::receive_webhook(
        &connection,
        json!({
            "id":"evt-same-payment-different-event","event":"PAYMENT_RECEIVED",
            "payment":{"id":provider_charge_id,"externalReference":row.3,"value":100.00,"currency":"BRL"}
        }),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    payments::receive_webhook(
        &connection,
        json!({
            "id":"evt-confirmed-after-received","event":"PAYMENT_CONFIRMED",
            "payment":{"id":provider_charge_id,"externalReference":row.3,"value":100.00,"currency":"BRL"}
        }),
    )
    .await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("recebido")
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND provider_payment_id={provider_charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={firm.id} AND status='processado' AND charge_id={charge_id}").scalar::<i64>().await?, Some(4));
    Ok(())
}

#[laravel::test]
async fn credential_rotation_during_remote_create_cancels_the_remote_charge_and_marks_local_error(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, _) = connect(firm.id, &admin, membership_id, account_id).await?;
    let fake = payments::FakeProvider::default();
    *fake.account_identity.lock().unwrap() = "wallet-stable".into();
    payments::validate_connection(firm.id, connection_id, &fake).await?;
    fake.block_create.store(true, std::sync::atomic::Ordering::SeqCst);

    let create = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id);
    let rotate = async {
        fake.create_started.notified().await;
        let (charge_id, version_snapshot) = query!(
            "SELECT id,credential_version_snapshot FROM finance_charges WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .select_one_as::<(i64, i64)>()
        .await?
        .unwrap();
        let rotated = payments::Credentials {
            api_key: "test-rotated-same-account-key".into(),
            environment: "sandbox".into(),
        };
        payments::rotate_connection_credentials(firm.id, connection_id, rotated, "wallet-stable", admin.id).await?;
        assert_eq!(
            query!(
                "SELECT credential_version FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
            )
            .scalar::<i64>()
            .await?,
            Some(version_snapshot + 1)
        );
        fake.release_create.notify_one();
        Ok::<i64, laravel::Error>(charge_id)
    };
    let (created, charge_id) = tokio::join!(create, rotate);
    let charge_id = charge_id?;
    assert!(created.is_err());

    let saved = query!("SELECT status,provider_charge_id,last_error_code FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
        .select_one_as::<(String,Option<String>,Option<String>)>().await?.unwrap();
    assert_eq!(saved.0, "erro");
    assert_eq!(saved.2.as_deref(), Some("credentials_rotated_during_creation"));
    assert!(
        saved.1.is_some(),
        "persist the remote id before reporting the credential race"
    );
    assert_eq!(fake.cancelled_ids.lock().unwrap().as_slice(), &[saved.1.unwrap()]);
    Ok(())
}

#[laravel::test]
async fn cancellation_waits_for_creation_lease_then_finds_and_cancels_late_charge_without_unique_index_conflict(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();
    fake.block_create.store(true, std::sync::atomic::Ordering::SeqCst);
    let create = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id);
    let cancel_during_create = async {
        fake.create_started.notified().await;
        let charge_id = query!("SELECT id FROM finance_charges WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
        payments::cancel_charge(firm.id, charge_id, &fake, admin.id).await?;
        assert_eq!(
            payments::process_pending_cancellations(&fake, 50).await?,
            0,
            "a live provider create lease protects the in-flight remote request"
        );
        fake.release_create.notify_one();
        Ok::<i64, laravel::Error>(charge_id)
    };
    let (created, cancelled) = tokio::join!(create, cancel_during_create);
    let charge_id = cancelled?;
    assert_eq!(created?, charge_id);
    fake.block_create.store(false, std::sync::atomic::Ordering::SeqCst);
    query!("UPDATE finance_charges SET provider_creation_lease_until=now()-interval '1 second',cancellation_next_attempt_at=now() WHERE firm_id={firm.id} AND id={charge_id}").update().await?;
    assert_eq!(payments::process_pending_cancellations(&fake, 50).await?, 1);
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );

    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    let provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    payments::receive_webhook(&connection, json!({"id":"evt-late-after-cancel","event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pago_apos_cancelamento")
    );
    assert_eq!(query!("SELECT status FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id='evt-late-after-cancel'").scalar::<String>().await?.as_deref(), Some("requer_conciliacao"));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(0));
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={firm.id} AND title='Pagamento recebido sem título em aberto — conciliar'").scalar::<i64>().await?, Some(1));
    let replacement = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    assert_ne!(
        replacement, charge_id,
        "late receipt status is excluded from the one-active-charge index"
    );
    Ok(())
}

#[laravel::test]
async fn expired_webhook_worker_cannot_commit_after_a_new_claim_replaces_its_token(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &provider_id, "provider-payment-stale-worker", 9_900);
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    payments::receive_webhook(&connection, json!({"id":"evt-stale-worker","event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}})).await?;
    fake.block_get.store(true, std::sync::atomic::Ordering::SeqCst);
    let worker = payments::process_webhook_inbox(&fake, 50);
    let reclaim = async {
        fake.get_started.notified().await;
        query!("UPDATE payment_webhook_inbox SET claim_token=gen_random_uuid(),processing_lease_until=now()+interval '5 minutes' WHERE firm_id={firm.id} AND provider_event_id='evt-stale-worker'").update().await?;
        fake.release_get.notify_one();
        Ok::<(), laravel::Error>(())
    };
    let (worker_result, reclaimed) = tokio::join!(worker, reclaim);
    reclaimed?;
    assert_eq!(worker_result?, 0);
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(0));
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pendente")
    );

    fake.block_get.store(false, std::sync::atomic::Ordering::SeqCst);
    query!("UPDATE payment_webhook_inbox SET status='pendente',claim_token=NULL,processing_lease_until=NULL,next_attempt_at=now() WHERE firm_id={firm.id} AND provider_event_id='evt-stale-worker'").update().await?;
    assert_eq!(payments::process_webhook_inbox(&fake, 50).await?, 1);
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?, Some(1));
    Ok(())
}

#[laravel::test]
async fn concurrent_provider_receipt_and_title_cancellation_finish_without_deadlock_or_double_booking(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &provider_id, "provider-payment-cancel-race", 9_900);
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    payments::receive_webhook(&connection, json!({"id":"evt-cancel-race","event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}})).await?;

    let (cancel, worker) = tokio::join!(
        finance::cancel_title(firm.id, title_id, "Corrida de cancelamento", admin.id),
        payments::process_webhook_inbox(&fake, 50),
    );
    worker?;
    let receipts = query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id} AND kind='receipt'").scalar::<i64>().await?.unwrap_or(0);
    if cancel.is_ok() {
        assert_eq!(receipts, 0);
        assert_eq!(
            query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
                .scalar::<String>()
                .await?
                .as_deref(),
            Some("pago_apos_cancelamento")
        );
        assert_eq!(query!("SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={firm.id} AND charge_id={charge_id} AND task_kind='reconcile_unmatched_receipt'").scalar::<i64>().await?, Some(1));
    } else {
        assert_eq!(receipts, 1);
        assert_eq!(
            query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
                .scalar::<String>()
                .await?
                .as_deref(),
            Some("recebido")
        );
    }
    assert!(receipts <= 1);
    Ok(())
}

#[laravel::test]
async fn asaas_requests_use_https_explicit_zero_fees_and_no_protest_fields_with_sanitized_transport_errors(
    _app: Application,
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
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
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
    let (firm, admin, _) = setup(&app).await?;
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

#[laravel::test]
async fn crm_merge_reassigns_charge_and_retention_erasure_wipes_payer_snapshot_but_keeps_ledger(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let source = payer(firm.id).await?;
    let target = payer(firm.id).await?;
    document(firm.id, source.id, &admin, membership_id).await?;
    let title_id = receivable(firm.id, &admin, membership_id, source.id, None, 10_000).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let provider_charge_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    {
        let mut charges = fake.charges.lock().unwrap();
        charges[0].status = "RECEIVED".into();
        charges[0].net_cents = Some(9_950);
        charges[0].payment_id = Some("provider-payment-retention".into());
        charges[0].paid_on = Some("2027-01-20".into());
    }
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    payments::receive_webhook(&connection, json!({"id":"evt-retention","event":"PAYMENT_RECEIVED","payment":{"id":provider_charge_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(1));

    contact_merge::merge(&admin, firm.id, source.id, target.id).await?;
    assert_eq!(
        query!("SELECT contact_id FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
            .scalar::<i64>()
            .await?,
        Some(target.id)
    );
    assert_eq!(query!("SELECT metadata->'moved'->>'finance_charges' FROM activity_log WHERE firm_id={firm.id} AND action='crm.contact.merged' AND subject_id={target.id}").scalar::<String>().await?.as_deref(), Some("1"));
    let closed_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(target.id), title: "Caso encerrado para retenção" }).await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2027-01-01' WHERE firm_id={firm.id} AND id={closed_case.id}"
    )
    .update()
    .await?;
    assert_eq!(crm_retention::sweep_firm(firm.id, date(2033, 1, 1)).await?, 1);
    let erased = query!("SELECT contact_id,payer_name_encrypted,payer_document_encrypted FROM finance_charges WHERE firm_id={firm.id} AND id={charge_id}")
        .select_one_as::<(Option<i64>,Option<String>,Option<String>)>()
        .await?
        .unwrap();
    assert_eq!(erased, (None, None, None));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={charge_id} AND kind='receipt'").scalar::<i64>().await?, Some(1));
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm.id} AND s.charge_id={charge_id} AND s.kind='receipt'").scalar::<i64>().await?, Some(10_000));
    Ok(())
}

#[laravel::test]
async fn partial_receipts_use_title_fee_snapshots_and_zero_fee_creates_no_fee_entry(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let partial_title = receivable(firm.id, &admin, membership_id, contact.id, None, 30_000).await?;
    query!("UPDATE finance_title_charges SET multa_bps=250,encargos_mode='contratual',contratual_monthly_bps=125 WHERE firm_id={firm.id} AND title_id={partial_title}").update().await?;
    finance::settle_title(
        firm.id,
        partial_title,
        finance::NewSettlement {
            account_id,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-01-10",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let zero_fee_title = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    query!("UPDATE finance_title_charges SET multa_bps=150,encargos_mode='legal',contratual_monthly_bps=NULL WHERE firm_id={firm.id} AND title_id={zero_fee_title}").update().await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();
    let partial_charge = payments::create_charge(
        firm.id,
        partial_title,
        "pix",
        Some(10_000),
        "2027-02-01",
        &fake,
        admin.id,
    )
    .await?;
    assert_eq!(fake.requests.lock().unwrap()[0].multa_bps, 250);
    assert_eq!(fake.requests.lock().unwrap()[0].interest_monthly_bps, 125);
    let zero_fee_charge =
        payments::create_charge(firm.id, zero_fee_title, "pix", None, "2027-02-01", &fake, admin.id).await?;
    assert_eq!(fake.requests.lock().unwrap()[1].multa_bps, 150);
    assert_eq!(
        fake.requests.lock().unwrap()[1].interest_monthly_bps,
        0,
        "legal IPCA plus legal rate remains computed in ActaZ"
    );
    let partial_provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={partial_charge}")
            .scalar::<String>()
            .await?
            .unwrap();
    let zero_fee_provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={zero_fee_charge}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &partial_provider_id, "provider-payment-partial", 10_400);
    mark_provider_paid(&fake, &zero_fee_provider_id, "provider-payment-zero-fee", 10_000);
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    for (event_id, provider_id, cents) in [
        ("evt-partial-fee", partial_provider_id.as_str(), 105.00),
        ("evt-zero-fee", zero_fee_provider_id.as_str(), 100.00),
    ] {
        payments::receive_webhook(&connection, json!({"id":event_id,"event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":cents,"currency":"BRL"}})).await?;
    }
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm.id} AND s.charge_id={partial_charge} AND s.kind='receipt'").scalar::<i64>().await?, Some(10_500));
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm.id} AND s.charge_id={partial_charge} AND s.kind='fee'").scalar::<i64>().await?, Some(100));
    assert_eq!(query!("SELECT principal_cents,acrescimo_cents FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={partial_title} AND reversed_by_entry_id IS NULL ORDER BY id DESC LIMIT 1").select_one_as::<(i64,i64)>().await?, Some((10_000,500)));
    assert_eq!(query!("SELECT amount_cents FROM finance_entries e JOIN finance_charge_settlements s ON s.firm_id=e.firm_id AND s.entry_id=e.id WHERE s.firm_id={firm.id} AND s.charge_id={zero_fee_charge} AND s.kind='receipt'").scalar::<i64>().await?, Some(10_000));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id={zero_fee_charge} AND kind='fee'").scalar::<i64>().await?, Some(0));
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={partial_title}")
            .scalar::<i64>()
            .await?,
        Some(30_000)
    );
    assert_eq!(query!("SELECT amount_cents-COALESCE((SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={partial_title} AND reversed_by_entry_id IS NULL),0) FROM finance_titles WHERE firm_id={firm.id} AND id={partial_title}").scalar::<i64>().await?, Some(10_000));
    Ok(())
}

#[laravel::test]
async fn title_lifecycle_cancels_provider_charge_and_unmatched_received_payments_require_reconciliation(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup(&app).await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    let (connection_id, token) = connect(firm.id, &admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .update()
    .await?;
    let fake = payments::FakeProvider::default();

    let cancelled_title = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let cancelled_charge =
        payments::create_charge(firm.id, cancelled_title, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let cancelled_provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={cancelled_charge}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &cancelled_provider_id, "provider-payment-cancelled-title", 9_900);
    finance::cancel_title(firm.id, cancelled_title, "Cancelamento administrativo", admin.id).await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={cancelled_charge}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelamento_pendente")
    );

    let paid_title = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let paid_charge = payments::create_charge(firm.id, paid_title, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let paid_provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={paid_charge}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &paid_provider_id, "provider-payment-already-paid", 9_900);
    finance::settle_title(
        firm.id,
        paid_title,
        finance::NewSettlement {
            account_id,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-01-10",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={paid_charge}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelamento_pendente")
    );

    let partial_title = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let partial_charge =
        payments::create_charge(firm.id, partial_title, "pix", None, "2027-02-01", &fake, admin.id).await?;
    let partial_provider_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm.id} AND id={partial_charge}")
            .scalar::<String>()
            .await?
            .unwrap();
    mark_provider_paid(&fake, &partial_provider_id, "provider-payment-over-remaining", 9_900);
    finance::settle_title(
        firm.id,
        partial_title,
        finance::NewSettlement {
            account_id,
            principal_cents: 6_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-01-10",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(payments::process_pending_cancellations(&fake, 50).await?, 2);
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charges WHERE firm_id={firm.id} AND id IN ({cancelled_charge},{paid_charge}) AND status='cancelado'").scalar::<i64>().await?, Some(2));

    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm.id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let connection = payments::authenticate_webhook(&public_id, &token).await?;
    for (event, provider_id) in [
        ("evt-title-cancelled", cancelled_provider_id.as_str()),
        ("evt-title-fully-paid", paid_provider_id.as_str()),
        ("evt-title-over-remaining", partial_provider_id.as_str()),
    ] {
        payments::receive_webhook(
            &connection,
            json!({"id":event,"event":"PAYMENT_RECEIVED","payment":{"id":provider_id,"value":100.00,"currency":"BRL"}}),
        )
        .await?;
    }
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={firm.id} AND provider_event_id IN ('evt-title-cancelled','evt-title-fully-paid','evt-title-over-remaining') AND status='requer_conciliacao'").scalar::<i64>().await?, Some(3));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charges WHERE firm_id={firm.id} AND id IN ({cancelled_charge},{paid_charge}) AND status='pago_apos_cancelamento'").scalar::<i64>().await?, Some(2));
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={partial_charge}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("requer_conciliacao")
    );
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_event_tasks WHERE firm_id={firm.id} AND task_kind='reconcile_unmatched_receipt' AND charge_id IN ({cancelled_charge},{paid_charge},{partial_charge})").scalar::<i64>().await?, Some(3));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_charge_settlements WHERE firm_id={firm.id} AND charge_id IN ({cancelled_charge},{paid_charge},{partial_charge}) AND kind='receipt'").scalar::<i64>().await?, Some(0));
    payments::receive_webhook(&connection, json!({"id":"evt-title-cancelled-duplicate","event":"PAYMENT_RECEIVED","payment":{"id":cancelled_provider_id,"value":100.00,"currency":"BRL"}})).await?;
    payments::process_webhook_inbox(&fake, 50).await?;
    assert_eq!(query!("SELECT count(*)::bigint FROM tasks WHERE firm_id={firm.id} AND title='Pagamento recebido sem título em aberto — conciliar'").scalar::<i64>().await?, Some(3));

    let failure_title = receivable(firm.id, &admin, membership_id, contact.id, None, 10_000).await?;
    let failure_charge =
        payments::create_charge(firm.id, failure_title, "pix", None, "2027-02-01", &fake, admin.id).await?;
    finance::cancel_title(firm.id, failure_title, "Cancelamento com indisponibilidade", admin.id).await?;
    *fake.cancel_failures_remaining.lock().unwrap() = 8;
    for _ in 0..8 {
        query!("UPDATE finance_charges SET cancellation_next_attempt_at=now() WHERE firm_id={firm.id} AND id={failure_charge}").update().await?;
        payments::process_pending_cancellations(&fake, 50).await?;
    }
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm.id} AND id={failure_charge}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("erro")
    );
    assert_eq!(
        query!("SELECT cancellation_attempts FROM finance_charges WHERE firm_id={firm.id} AND id={failure_charge}")
            .scalar::<i16>()
            .await?,
        Some(8)
    );
    let admin_page = app.get(PAGE).acting_as(&admin).await;
    assert!(
        admin_page.assert_inertia().page().props["inbox_errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["kind"] == "cancelamento")
    );
    Ok(())
}
