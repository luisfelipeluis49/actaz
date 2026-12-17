use app::models::{Contact, Firm, User};
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};

mod dedupe;
mod merge;

async fn seed() -> laravel::Result<i64> {
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?
        .id)
}

fn submission(app: &Application, email: &str, phone: &str, consent: &str) -> TestRequest {
    app.post("/contato")
        .from("/contato")
        .header("User-Agent", "CRM integration test")
        .with_ip(std::net::Ipv4Addr::new(192, 0, 2, 42))
        .form([
            ("first_name", "Contato"),
            ("last_name", "Teste"),
            ("email", email),
            ("phone", phone),
            ("message", "Preciso revisar um contrato."),
            ("privacy_acknowledged", "1"),
            ("newsletter", consent),
            ("service_sensitive_data", consent),
            ("consent_text_version", "2026-12-04.v1"),
        ])
}

async fn contact(firm_id: i64, email: &str) -> laravel::Result<Contact> {
    Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::email.eq(email))
        .first_or_fail()
        .await
}

async fn member(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

fn merge(app: &Application, user: &User, source: i64, target: i64) -> TestRequest {
    app.post(format!("/erp/crm/contatos/{source}/mesclar"))
        .acting_as(user)
        .json(json!({ "target_contact_id": target }))
}

fn assert_public_responses_equal(a: &TestResponse, b: &TestResponse) {
    assert_eq!(a.status(), b.status());
    assert_eq!(a.text(), b.text());
    assert_eq!(a.header("location"), b.header("location"));
    assert_eq!(a.session("status"), b.session("status"));
    assert!(a.session("status").is_some());
}
