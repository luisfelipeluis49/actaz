//! Two firms on two hosts: each one shows only its own data (#495, ADR 0091).

use app::models::firm::{PublicOabRegistration, PublicSiteIdentity};
use app::models::{FaqItem, Firm, PublicSiteContent, PublishedLawyer};
use laravel::model::create;
use laravel::testing::{TestResponse, prelude::*};

mod areas;
mod assistant_and_mail;
mod settings;
mod switch;
mod walk;

const DEMO_HOST: &str = "localhost";
const HOST: &str = "mouratavares.example.test";

/// Words of the demo firm that its data holds. The words of its pages are checked in `tests/own-website.test.mjs`.
const DEMO_WORDS: [&str; 5] = ["gammaro", "97272", "ibirapuera", "9999999", "direito-tributario"];
const OWN_WORDS: [&str; 6] = ["moura", "tavares", "97777", "jatob", "54321", "10h-17h"];

/// A firm that has filled in everything.
async fn published_firm() -> laravel::Result<Firm> {
    let faq = FaqItem {
        question: "O escritório Moura atende por vídeo?".to_owned(),
        answer: "Sim, com hora marcada.".to_owned(),
    };
    create!(Firm::factory() {
        name: "Moura & Tavares Advocacia",
        slug: "moura-tavares",
        domain: Some(HOST.to_owned()),
        faq_items: serde_json::to_value([faq]).unwrap_or_default(),
        public_site_identity: Some(identity()),
        public_site_content: Some(content()),
    })
    .await
}

fn identity() -> PublicSiteIdentity {
    PublicSiteIdentity {
        responsible_name: Some("Beatriz Moura".to_owned()),
        registrations: vec![PublicOabRegistration {
            state: "RJ".to_owned(),
            number: "54321".to_owned(),
        }],
        revocation_email: Some("privacidade@mouratavares.example.test".to_owned()),
        ..PublicSiteIdentity::default()
    }
}

fn content() -> PublicSiteContent {
    PublicSiteContent {
        revision: 1,
        phone: Some("+5521977776666".to_owned()),
        email: Some("contato@mouratavares.example.test".to_owned()),
        address: Some("Rua Jatobá, 4321, Niterói/RJ".to_owned()),
        office_hours: Some("10h-17h".to_owned()),
        practice_areas: vec!["direito-do-consumidor".to_owned(), "direito-imobiliario".to_owned()],
        lawyers: vec![PublishedLawyer {
            name: "Beatriz Moura".to_owned(),
            state: "RJ".to_owned(),
            number: "54321".to_owned(),
        }],
        demo: None,
    }
}

/// A firm from before the content moved out of the code: online, with nothing but its name.
async fn bare_firm() -> laravel::Result<Firm> {
    create!(Firm::factory() {
        name: "Escritório Recém Criado",
        domain: Some(HOST.to_owned()),
    })
    .await
}

fn found<'a>(words: &[&'a str], text: &str) -> Vec<&'a str> {
    let text = text.to_lowercase();
    words.iter().copied().filter(|word| text.contains(word)).collect()
}

async fn get(app: &Application, host: &str, path: &str) -> TestResponse {
    app.get(path).header("host", host).await
}
