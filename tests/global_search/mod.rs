//! Ctrl+K (#519): what the server search finds, and for whom.

use app::models::{CaseMember, Contact, Firm, LegalCase, SealedCaseView, User, VaultAccessLog};
use app::services::vault::{self, NewDocument};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, member_with_permissions, seeded_firm, seeded_user};

mod cases;
mod records;

const SEARCH: &str = "/erp/busca";

struct Office {
    firm: Firm,
    admin: User,
    lawyer: User,
}

async fn office() -> laravel::Result<Office> {
    Ok(Office {
        firm: seeded_firm().await?,
        admin: seeded_user(ADMIN_EMAIL).await?,
        lawyer: seeded_user(LAWYER_EMAIL).await?,
    })
}

async fn contact(firm: &Firm, name: &str, email: Option<&str>, phone: Option<&str>) -> laravel::Result<Contact> {
    create!(Contact::factory() {
        firm_id: firm.id,
        name: name,
        email: email.map(str::to_owned),
        phone: phone.map(str::to_owned),
    })
    .await
}

async fn case(firm: &Firm, title: &str, number: Option<&str>, client: Option<&Contact>) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: title,
        case_number: number.map(str::to_owned),
        contact_id: client.map(|client| client.id),
    })
    .await
}

async fn document(firm: &Firm, author: &User, title: &str, case_id: Option<i64>) -> laravel::Result<i64> {
    let document = vault::store_bytes(
        firm.id,
        NewDocument {
            title,
            kind: "other",
            legal_case_id: case_id,
            contact_id: None,
            uploaded_by_id: Some(author.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: false,
        },
        b"%PDF-1.4\n%synthetic\n".to_vec(),
    )
    .await?;
    Ok(document.id)
}

/// The labels of one group of the answer, in its order.
async fn found(app: &Application, user: &User, group: &str, typed: &str) -> Vec<String> {
    let response = app.post(SEARCH).json(json!({ "q": typed })).acting_as(user).await;
    let answer: Value = response.assert_ok().json();
    let groups = answer["groups"].as_array().expect("a list of groups");
    groups
        .iter()
        .filter(|entry| entry["id"] == group)
        .flat_map(|entry| entry["items"].as_array().expect("items"))
        .map(|item| item["label"].as_str().expect("a label").to_owned())
        .collect()
}

/// Every line of the answer opens a page.
async fn assert_every_hit_opens(app: &Application, user: &User, typed: &str) {
    let response = app.post(SEARCH).json(json!({ "q": typed })).acting_as(user).await;
    let answer: Value = response.assert_ok().json();
    let groups = answer["groups"].as_array().expect("a list of groups");
    let hrefs: Vec<&str> = groups
        .iter()
        .flat_map(|group| group["items"].as_array().expect("items"))
        .map(|item| item["href"].as_str().expect("an address"))
        .collect();
    assert_eq!(hrefs.len(), groups.len(), "one record of each group: {hrefs:?}");
    for href in hrefs {
        app.get(href).acting_as(user).await.assert_ok();
    }
}
