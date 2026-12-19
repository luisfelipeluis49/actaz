use super::*;

struct ForeignSeed {
    account_id: i64,
    contact_id: i64,
    title_id: i64,
    connection_id: i64,
    charge_id: i64,
}

fn boleto_gate_evidence(dashboard_verified: bool) -> serde_json::Value {
    json!({
        "provider_confirmed":true,"provider_on":"2027-01-15","provider_reference":"Provider letter #42",
        "settings_verified":true,"settings_on":"2027-01-15","settings_reference":"API settings evidence #43",
        "dashboard_verified":dashboard_verified,"dashboard_on":"2027-01-15","dashboard_reference":"Dashboard evidence #44",
        "serasa_verified":true,"serasa_on":"2027-01-15","serasa_reference":"Serasa evidence #45"
    })
}

async fn assert_webhook_rotation_and_secret_storage(
    firm_id: i64,
    admin: &User,
    connection_id: i64,
    first_token: String,
    contact_id: i64,
) -> laravel::Result<()> {
    let reveal_id = payments::regenerate_webhook_token(firm_id, connection_id, admin.id).await?;
    let (rotated_token, _) = payments::consume_secret_reveal(firm_id, admin.id, &reveal_id).await?;
    assert_ne!(first_token, rotated_token);
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    assert!(payments::authenticate_webhook(&public_id, &rotated_token).await.is_ok());
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND action='finance.payment_connection.token_regenerated' AND subject_id={connection_id}").scalar::<serde_json::Value>().await?, Some(json!({"kind":"webhook_token"})));
    let encrypted_credentials = query!(
        "SELECT credentials_encrypted FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    assert!(!encrypted_credentials.contains("test-only-key-not-a-real-secret"));
    assert_eq!(query!("SELECT count(*)::bigint FROM finance_contact_documents WHERE firm_id={firm_id} AND contact_id={contact_id} AND document_encrypted='52998224725'").scalar::<i64>().await?, Some(0));
    assert_eq!(query!("SELECT count(*)::bigint FROM activity_log WHERE firm_id={firm_id} AND metadata::text LIKE '%test-only-key-not-a-real-secret%'").scalar::<i64>().await?, Some(0));
    Ok(())
}

async fn assert_boleto_request_is_generic(
    firm_id: i64,
    title_id: i64,
    boleto: i64,
    fake: &payments::FakeProvider,
) -> laravel::Result<Encrypted<String>> {
    let saved = query!(
        "SELECT generic_description,provider_charge_id FROM finance_charges WHERE firm_id={firm_id} AND id={boleto}"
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
        query!("SELECT payment_line_encrypted FROM finance_charges WHERE firm_id={firm_id} AND id={boleto}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert_eq!(stored_line.as_str(), "fake-identification-field-fake-1");
    assert!(!stored_line.as_str().contains("https://fake.invalid"));
    Ok(stored_line)
}

async fn assert_history_hides_line(app: &Application, admin: &User, stored_line: &str) {
    let private_history = app.get(PAGE).acting_as(admin).await;
    private_history
        .assert_header("cache-control", "private, no-store")
        .assert_inertia()
        .component("Erp/Finance/Charges")
        .equals("charges.0.payment_line", stored_line);
    assert!(private_history.assert_inertia().page().encrypt_history);
}

async fn cancel_and_process(
    firm_id: i64,
    charge_id: i64,
    fake: &payments::FakeProvider,
    admin_id: i64,
) -> laravel::Result<()> {
    payments::cancel_charge(firm_id, charge_id, fake, admin_id).await?;
    assert_eq!(payments::process_pending_cancellations(fake, 50).await?, 1);
    Ok(())
}

async fn assert_boleto_gate_closed(app: &Application, admin: &User, firm_id: i64) -> laravel::Result<()> {
    app.post("/erp/financeiro/cobrancas/liberacao-boleto")
        .acting_as(admin)
        .json(boleto_gate_evidence(false))
        .await
        .assert_status(422);
    assert_eq!(
        query!("SELECT boleto_liberado FROM firms WHERE id={firm_id}")
            .scalar::<bool>()
            .await?,
        Some(false)
    );
    Ok(())
}

async fn open_boleto_gate(app: &Application, admin: &User) {
    app.post("/erp/financeiro/cobrancas/liberacao-boleto")
        .acting_as(admin)
        .json(boleto_gate_evidence(true))
        .await
        .assert_redirect();
}

async fn assert_released_boleto_recorded(firm_id: i64, released: i64, connection_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT amount_cents FROM finance_charges WHERE firm_id={firm_id} AND id={released}")
            .scalar::<i64>()
            .await?,
        Some(2_500)
    );
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND action='finance.charge.created' AND subject_id={released}").scalar::<serde_json::Value>().await?, Some(json!({"kind":"boleto"})));
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND action='finance.payment_connection.created' AND subject_id={connection_id}").scalar::<serde_json::Value>().await?, Some(json!({"kind":"asaas"})));
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND action='finance.payment_boleto.released' AND subject_id={firm_id}").scalar::<serde_json::Value>().await?, Some(json!({"kind":"full_provider_safety_attestation"})));
    Ok(())
}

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
    assert_webhook_rotation_and_secret_storage(firm.id, &admin, connection_id, first_token, contact.id).await?;
    let fake = payments::FakeProvider::default();

    let boleto = payments::create_charge(firm.id, title_id, "boleto", None, "2027-02-01", &fake, admin.id).await?;
    assert!(
        payments::create_charge(firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id)
            .await
            .is_err()
    );
    let stored_line = assert_boleto_request_is_generic(firm.id, title_id, boleto, &fake).await?;
    assert_history_hides_line(&app, &admin, stored_line.as_str()).await;
    cancel_and_process(firm.id, boleto, &fake, admin.id).await?;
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
    cancel_and_process(firm.id, pix, &fake, admin.id).await?;
    assert_boleto_gate_closed(&app, &admin, firm.id).await?;
    open_boleto_gate(&app, &admin).await;
    let released =
        payments::create_charge(firm.id, title_id, "boleto", Some(2_500), "2027-02-01", &fake, admin.id).await?;
    assert_released_boleto_recorded(firm.id, released, connection_id).await?;
    Ok(())
}

async fn assert_webhook_rejects_bad_token(app: &Application, public_id: &str, token: &str) {
    assert!(payments::constant_time_token_eq(token, token));
    assert!(!payments::constant_time_token_eq(token, "wrong-token"));
    let response = app
        .post(format!("/webhooks/pagamentos/asaas/{public_id}"))
        .header("asaas-access-token", "wrong-token")
        .json(json!({"id":"evt-bad","event":"PAYMENT_CONFIRMED"}))
        .await;
    response.assert_status(401);
}

async fn assert_duplicate_webhook_stored_once(
    app: &Application,
    firm_id: i64,
    public_id: &str,
    token: &str,
) -> laravel::Result<()> {
    let event = json!({"id":"evt-duplicate","event":"PAYMENT_CONFIRMED","payment":{"id":"pay-unknown"}});
    for _ in 0..2 {
        app.post(format!("/webhooks/pagamentos/asaas/{public_id}"))
            .header("asaas-access-token", token)
            .json(event.clone())
            .await
            .assert_ok();
    }
    assert_eq!(query!("SELECT count(*)::bigint FROM payment_webhook_inbox WHERE firm_id={firm_id} AND provider_event_id='evt-duplicate'").scalar::<i64>().await?, Some(1));
    let oversized = json!({"id":"evt-oversized","event":"PAYMENT_CONFIRMED","padding":"x".repeat(256 * 1024)});
    app.post(format!("/webhooks/pagamentos/asaas/{public_id}"))
        .header("asaas-access-token", token)
        .json(oversized)
        .await
        .assert_status(413);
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
    assert_webhook_rejects_bad_token(&app, &public_id, &token).await;
    assert_duplicate_webhook_stored_once(&app, firm.id, &public_id, &token).await
}

async fn saves_cnpj(firm_id: i64, contact_id: i64, membership_id: i64, admin_id: i64, cnpj: &str) -> bool {
    payments::save_payer_document(firm_id, contact_id, "cnpj", cnpj, membership_id, admin_id)
        .await
        .is_ok()
}

#[laravel::test]
async fn alphanumeric_cnpj_is_validated_and_sent_to_the_fake_provider(_: Application) -> laravel::Result<()> {
    let (firm, admin, membership_id) = setup().await?;
    let account_id = bank_account(firm.id, &admin).await?;
    let contact = payer(firm.id).await?;
    document(firm.id, contact.id, &admin, membership_id).await?;
    assert!(saves_cnpj(firm.id, contact.id, membership_id, admin.id, "00.000.000/E08G-12").await);
    assert!(!saves_cnpj(firm.id, contact.id, membership_id, admin.id, "00.000.000/E08G-13").await);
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

async fn seed_foreign_firm(firm_id: i64, admin: &User) -> laravel::Result<ForeignSeed> {
    let foreign_firm = create!(Firm::factory() {}).await?;
    let membership_id = membership(foreign_firm.id, admin.id).await?;
    query!("INSERT INTO finance_categories(firm_id,code,name,nature) SELECT {foreign_firm.id},code,name,nature FROM finance_categories WHERE firm_id={firm_id} AND code='honorarios_contratuais' ON CONFLICT(firm_id,code) DO NOTHING")
        .insert()
        .await?;
    let account_id = bank_account(foreign_firm.id, admin).await?;
    let contact = payer(foreign_firm.id).await?;
    document(foreign_firm.id, contact.id, admin, membership_id).await?;
    let title_id = receivable(foreign_firm.id, admin, membership_id, contact.id, None, 10_000).await?;
    let fake = payments::FakeProvider::default();
    let (connection_id, _) = connect(foreign_firm.id, admin, membership_id, account_id).await?;
    let charge_id =
        payments::create_charge(foreign_firm.id, title_id, "pix", None, "2027-02-01", &fake, admin.id).await?;
    Ok(ForeignSeed {
        account_id,
        contact_id: contact.id,
        title_id,
        connection_id,
        charge_id,
    })
}

async fn assert_foreign_charge_writes_404(app: &Application, admin: &User, foreign: &ForeignSeed) {
    let title_id = foreign.title_id;
    app.post(format!("/erp/financeiro/titulos/{title_id}/cobrancas"))
        .acting_as(admin)
        .json(json!({"kind":"pix","due_on":"2027-02-01"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/titulos/{title_id}/cobrancas"))
        .acting_as(admin)
        .json(json!({"kind":"pix","amount_brl":"not money","due_on":"2027-02-01"}))
        .await
        .assert_status(404);
    let charge_id = foreign.charge_id;
    app.post(format!("/erp/financeiro/cobrancas/{charge_id}/cancelamento"))
        .acting_as(admin)
        .await
        .assert_status(404);
}

async fn assert_collaborator_denied(
    app: &Application,
    collaborator: &User,
    title_id: i64,
    connection_id: i64,
    contact_id: i64,
) {
    app.post(format!("/erp/financeiro/titulos/{title_id}/cobrancas"))
        .acting_as(collaborator)
        .json(json!({"kind":"pix","amount_brl":"not money","due_on":"not a date"}))
        .await
        .assert_status(403);
    app.put(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/conta"))
        .acting_as(collaborator)
        .json(json!({"settlement_account_id":"malformed"}))
        .await
        .assert_status(403);
    app.put(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/credenciais"))
        .acting_as(collaborator)
        .json(json!({"api_key":""}))
        .await
        .assert_status(403);
    app.post(format!("/erp/financeiro/cobrancas/documentos/{contact_id}"))
        .acting_as(collaborator)
        .json(json!({"document_kind":"","document":null}))
        .await
        .assert_status(403);
}

async fn assert_foreign_connection_writes_404(app: &Application, admin: &User, foreign: &ForeignSeed) {
    let connection_id = foreign.connection_id;
    app.put(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/conta"))
        .acting_as(admin)
        .json(json!({"settlement_account_id":"malformed"}))
        .await
        .assert_status(404);
    app.put(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/credenciais"))
        .acting_as(admin)
        .json(json!({"api_key":""}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/desconexao"))
        .acting_as(admin)
        .await
        .assert_status(404);
}

async fn assert_documents_scoped_to_firm(app: &Application, admin: &User, contact_id: i64, foreign_contact_id: i64) {
    app.post(format!("/erp/financeiro/cobrancas/documentos/{foreign_contact_id}"))
        .acting_as(admin)
        .json(json!({"document_kind":"","document":null}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/cobrancas/documentos/{contact_id}"))
        .acting_as(admin)
        .json(json!({"document_kind":"","document":null}))
        .await
        .assert_status(422);
}

async fn assert_settlement_account_scoping(
    app: &Application,
    admin: &User,
    connection_id: i64,
    foreign_account_id: i64,
) {
    app.put(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/conta"))
        .acting_as(admin)
        .json(json!({"settlement_account_id":"malformed"}))
        .await
        .assert_status(422);
    app.put(format!("/erp/financeiro/cobrancas/conexao/{connection_id}/conta"))
        .acting_as(admin)
        .json(json!({"settlement_account_id":foreign_account_id}))
        .await
        .assert_status(404);
}

async fn assert_foreign_account_rejected_for_new_connection(
    firm_id: i64,
    admin: &User,
    membership_id: i64,
    foreign_account_id: i64,
) {
    assert!(
        payments::create_connection(
            firm_id,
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
    let foreign = seed_foreign_firm(firm.id, &admin).await?;

    assert_foreign_charge_writes_404(&app, &admin, &foreign).await;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    assert_collaborator_denied(&app, &collaborator, title_id, connection_id, contact.id).await;
    assert_foreign_connection_writes_404(&app, &admin, &foreign).await;
    assert_documents_scoped_to_firm(&app, &admin, contact.id, foreign.contact_id).await;
    assert_settlement_account_scoping(&app, &admin, connection_id, foreign.account_id).await;
    assert_foreign_account_rejected_for_new_connection(firm.id, &admin, membership_id, foreign.account_id).await;
    assert!(foreign.title_id > 0 && foreign.account_id > 0 && charge_id > 0);
    Ok(())
}
