//! A stored text that no key opens does not break a page, is never replaced by accident and never leaves the system
//! (#519, ADR 0014). The tests about the WhatsApp token are in `whatsapp_assistant::unreadable_token`.

mod acts;
mod case_form;
mod case_pages;
mod contact_texts;
mod hidden_subject;
mod log_lines;
mod merge;
mod notice_words;
mod office_pages;
mod searches;

use app::models::{Contact, Firm, LegalCase, User};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, seeded_firm, seeded_user};

const PLACEHOLDER: &str = "Texto ilegível: fale com o suporte";
const TITLE: &str = "Guarda da criança";
const NUMBER: &str = "1000123-35.2024.8.26.0100";

struct Office {
    firm: Firm,
    admin: User,
    /// Sees no sealed case that they are not a member of.
    lawyer: User,
}

async fn office() -> laravel::Result<Office> {
    Ok(Office {
        firm: seeded_firm().await?,
        admin: seeded_user(ADMIN_EMAIL).await?,
        lawyer: seeded_user(LAWYER_EMAIL).await?,
    })
}

/// A text under a key that nobody has. Another one for each call, like every real one.
fn lost() -> laravel::Result<String> {
    Ok(Encrypter::new("test-only-key-that-nobody-has-!!", Cipher::Aes256Cbc)?.encrypt_string("segredo perdido")?)
}

/// A sealed case with a number, and its text under a lost key. Gives the ciphertext too.
async fn unreadable_case(office: &Office) -> laravel::Result<(LegalCase, String)> {
    let mut case = create!(LegalCase::factory() {
        firm_id: office.firm.id,
        title: TITLE,
        case_number: Some(NUMBER.to_owned()),
    })
    .await?;
    case.seal(office.admin.id).await?;
    let lost = lost()?;
    db::query!("UPDATE legal_cases SET sealed_text = {lost} WHERE id = {case.id}")
        .update()
        .await?;
    Ok((LegalCase::find_or_fail(case.id).await?, lost))
}

/// The ciphertext and the index of the number, as they are in the database.
async fn stored_text(case: &LegalCase) -> laravel::Result<(Option<String>, Option<String>)> {
    Ok(
        db::query!("SELECT sealed_text, case_number_index FROM legal_cases WHERE id = {case.id}")
            .select_one_as::<(Option<String>, Option<String>)>()
            .await?
            .expect("the case"),
    )
}

fn case_path(case: &LegalCase) -> String {
    format!("/erp/juridico/cases/{}", case.id)
}
