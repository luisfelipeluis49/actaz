use app::models::{Firm, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

mod intake;
mod save;
mod transfer;

const SETTINGS: &str = "/adm/site-identity";
const HOST: &str = "second.example.test";

async fn second_firm() -> laravel::Result<Firm> {
    create!(Firm::factory() {
        name: "Segundo Escritório",
        domain: Some(HOST.to_owned()),
    })
    .await
}

async fn demo_admin() -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await
}

async fn demo_firm() -> laravel::Result<Firm> {
    Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await
}

fn settings() -> serde_json::Value {
    json!({
        "responsible_name": "Sociedade Exemplo",
        "registrations": "sp 001.234\nRJ 5678B",
        "revocation_email": "privacidade@example.test",
        "revocation_phone": "+55 (11) 99987-6543",
        "transfer_mechanism": "anpd_standard_contractual_clauses",
        "transfer_destination_countries": "Estados Unidos e demais países onde o Google mantém infraestrutura",
    })
}

// CED arts. 39, 44 and 46 and Prov. 205/2021, Anexo Único, “Chatbot”:
// a site may show intake only with public identification and the required assistant notice.
fn app_with_gemini() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "test-token")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}
