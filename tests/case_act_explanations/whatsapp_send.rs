//! Who gets an approved explanation on WhatsApp, and until when that can change (#519, ADR 0082).

use std::sync::Arc;

use app::models::case_act_explanation::CaseActExplanation;
use app::models::{Contact, WhatsappThread};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient, WhatsappClientOverride};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::workflow::seed_simple_draft;
use super::{CaseFixture, app_with_gemini, seed_open_case_with_publication};
use crate::common::second_connection::{commit, own_pid, second, until_it_waits};

fn whatsapp(app: &Application) -> Arc<FakeWhatsappClient> {
    let client = Arc::new(FakeWhatsappClient::new("verify-519"));
    app.swap(WhatsappClientOverride(Some(client.clone() as Arc<dyn WhatsappClient>)));
    client
}

/// A conversation with an open window.
async fn open_thread(fix: &CaseFixture, phone: &str) -> laravel::Result<WhatsappThread> {
    let now = laravel::now().timestamp();
    create!(WhatsappThread {
        firm_id: fix.firm.id,
        contact_id: Some(fix.contact.id),
        phone_hash: format!("hash-{phone}"),
        phone_encrypted: phone.to_string(),
        window_expires_at: Some(now.checked_add(2.hours()).unwrap()),
        last_message_at: Some(now),
    })
    .await
}

async fn approve(app: &Application, fix: &CaseFixture, draft: &CaseActExplanation) -> TestResponse {
    let url = format!(
        "/erp/juridico/cases/{}/explicacoes/{}/aprovar",
        fix.legal_case.id, draft.id
    );
    let body = json!({ "approved_text": "Só para a cliente.", "publish_to_portal": true, "send_whatsapp": true, "revision": draft.revision });
    app.post(url).acting_as(&fix.admin).json(body).await
}

#[laravel::test(app = app_with_gemini)]
async fn a_number_that_left_the_client_gets_no_explanation(app: Application) -> laravel::Result<()> {
    let mut fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let draft = seed_simple_draft(&fix).await?;
    let sent = whatsapp(&app);
    open_thread(&fix, "5511999990001").await?;
    let contact: &mut Contact = &mut fix.contact;
    update!(contact {
        phone: Some("(11) 98888-0002".to_string())
    })
    .await?;

    let refused = approve(&app, &fix, &draft).await;

    refused.assert_status(422);
    assert!(refused.text().contains("não é mais o do cliente"), "{}", refused.text());
    assert!(sent.sent.lock().unwrap().is_empty());
    assert_eq!(CaseActExplanation::find_or_fail(draft.id).await?.status, "draft");

    // The conversation of the number that is theirs now is the one that counts, though it is older.
    open_thread(&fix, "5511988880002").await?;
    laravel::db::query!(
        "UPDATE whatsapp_threads SET last_message_at = now() - interval '1 day' WHERE phone_hash = 'hash-5511988880002'"
    )
    .update()
    .await?;
    approve(&app, &fix, &draft).await.assert_redirect();
    let sent = sent.sent.lock().unwrap();
    assert_eq!((sent.len(), sent[0].to_phone.as_str()), (1, "5511988880002"));
    Ok(())
}

/// A colleague raises the level while the approval runs: it waits for them, and then sends nothing.
#[laravel::test(app = app_with_gemini)]
async fn a_level_raised_during_the_approval_stops_the_message(app: Application) -> laravel::Result<()> {
    let fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let draft = seed_simple_draft(&fix).await?;
    let sent = whatsapp(&app);
    open_thread(&fix, "5511999990001").await?;
    let pid = own_pid().await?;
    commit(laravel::db::default_connection()?).await?;
    second()?
        .query("UPDATE legal_cases SET confidentiality_level = 'confidencial' WHERE id = $1")
        .bind(fix.legal_case.id)
        .update()
        .await?;
    let colleague = async {
        until_it_waits(pid).await?;
        commit(second()?).await
    };

    let (refused, committed) = tokio::join!(approve(&app, &fix, &draft), colleague);

    committed?;
    refused.assert_status(422);
    assert!(sent.sent.lock().unwrap().is_empty());
    assert_eq!(CaseActExplanation::find_or_fail(draft.id).await?.status, "draft");
    Ok(())
}
