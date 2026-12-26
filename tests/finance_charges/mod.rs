use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::services::{
    bank_reconciliation, contact_merge, crm_retention, finance, finance_books, month_closing, payments,
};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::json;

const PAGE: &str = "/erp/financeiro/cobrancas";
const PREVIOUS_KEY: &str = "fin-prev-key-1234567890123456789";

async fn setup() -> laravel::Result<(Firm, User, i64)> {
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

struct PixFixture {
    firm_id: i64,
    connection_id: i64,
    token: String,
    title_id: i64,
    charge_id: i64,
    provider_charge_id: String,
    public_id: String,
}

async fn pix_fixture(
    firm_id: i64,
    admin: &User,
    membership_id: i64,
    contact_id: i64,
    fake: &payments::FakeProvider,
    production: bool,
) -> laravel::Result<PixFixture> {
    let account_id = bank_account(firm_id, admin).await?;
    document(firm_id, contact_id, admin, membership_id).await?;
    let title_id = receivable(firm_id, admin, membership_id, contact_id, None, 10_000).await?;
    let (connection_id, token) = connect(firm_id, admin, membership_id, account_id).await?;
    if production {
        query!("UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm_id} AND id={connection_id}")
            .update()
            .await?;
    }
    let charge_id = payments::create_charge(firm_id, title_id, "pix", None, "2027-02-01", fake, admin.id).await?;
    let provider_charge_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    let public_id = query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    Ok(PixFixture {
        firm_id,
        connection_id,
        token,
        title_id,
        charge_id,
        provider_charge_id,
        public_id,
    })
}

async fn provider_charge_id(firm_id: i64, charge_id: i64) -> laravel::Result<String> {
    Ok(
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap(),
    )
}

async fn public_id_of(firm_id: i64, connection_id: i64) -> laravel::Result<String> {
    Ok(query!(
        "SELECT public_id::text FROM payment_provider_connections WHERE firm_id={firm_id} AND id={connection_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap())
}

async fn assert_charge_status(firm_id: i64, charge_id: i64, expected: &str) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT status FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some(expected)
    );
    Ok(())
}

/// Creates a receivable with a PIX charge and returns (title, charge, provider charge id).
async fn titled_charge(
    firm_id: i64,
    admin: &User,
    membership_id: i64,
    contact_id: i64,
    fake: &payments::FakeProvider,
) -> laravel::Result<(i64, i64, String)> {
    let title_id = receivable(firm_id, admin, membership_id, contact_id, None, 10_000).await?;
    let charge_id = payments::create_charge(firm_id, title_id, "pix", None, "2027-02-01", fake, admin.id).await?;
    let provider_charge_id =
        query!("SELECT provider_charge_id FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    Ok((title_id, charge_id, provider_charge_id))
}

async fn connected_production(
    firm_id: i64,
    admin: &User,
    membership_id: i64,
    account_id: i64,
) -> laravel::Result<(i64, String)> {
    let (connection_id, token) = connect(firm_id, admin, membership_id, account_id).await?;
    query!(
        "UPDATE payment_provider_connections SET environment='producao' WHERE firm_id={firm_id} AND id={connection_id}"
    )
    .update()
    .await?;
    Ok((connection_id, token))
}

async fn deliver_raw(
    firm_id: i64,
    connection_id: i64,
    token: &str,
    fake: &payments::FakeProvider,
    event: serde_json::Value,
) -> laravel::Result<()> {
    let public_id = public_id_of(firm_id, connection_id).await?;
    payments::receive_webhook(&payments::authenticate_webhook(&public_id, token).await?, event).await?;
    payments::process_webhook_inbox(fake, 50).await?;
    Ok(())
}

async fn deliver(fx: &PixFixture, fake: &payments::FakeProvider, event: serde_json::Value) -> laravel::Result<()> {
    payments::receive_webhook(&payments::authenticate_webhook(&fx.public_id, &fx.token).await?, event).await?;
    payments::process_webhook_inbox(fake, 50).await?;
    Ok(())
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

mod cancellation;
mod creation;
mod lifecycle;
mod provider;
mod rotation;
mod settlement;
mod unreadable;
