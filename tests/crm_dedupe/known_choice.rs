//! The choice in the question about a known contact (#519): who may choose, what may be chosen, and two requests at once.

use app::models::{Contact, Firm};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::known_contacts::{
    EMAIL, PHONE, assert_asked, contacts_of, known, matters, pending_follow_ups, type_lead, typist_without_access,
};
use super::{member, seed};

const CHANGED: &str = "O contato escolhido não tem este e-mail ou telefone. Confira os dados e salve novamente.";

#[laravel::test]
async fn two_members_at_once_cannot_both_find_nobody(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let before = contacts_of(firm_id).await?;

    let (first, second) = tokio::join!(
        Box::pin(async { type_lead(&app, &admin, json!({})).await }),
        Box::pin(async { type_lead(&app, &admin, json!({})).await }),
    );

    let mut statuses = [first.status().as_u16(), second.status().as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [302, 422]);
    assert_eq!(contacts_of(firm_id).await?, before + 1);
    let created = super::contact(firm_id, &EMAIL.to_uppercase()).await?;
    assert_eq!(pending_follow_ups(firm_id, created.id).await?, 3);
    Ok(())
}

#[laravel::test]
async fn the_same_matter_sent_twice_is_saved_once(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let maria = known(&app, firm_id, &admin).await?;
    let page = format!("/erp/crm/contacts/{}", maria.id);
    let answer = json!({ "existing_contact_id": maria.id });

    let (first, second) = tokio::join!(
        Box::pin(async { type_lead(&app, &admin, answer.clone()).await }),
        Box::pin(async { type_lead(&app, &admin, answer.clone()).await }),
    );
    first.assert_redirect_to(&page);
    second.assert_redirect_to(&page);
    assert_eq!(matters(firm_id, maria.id).await?, 2);

    // Later the same words are a new matter.
    app.travel(6.minutes());
    type_lead(&app, &admin, answer).await.assert_redirect_to(&page);
    assert_eq!(matters(firm_id, maria.id).await?, 3);
    Ok(())
}

/// Another text is another matter, and so is a consent that the first request did not have.
#[laravel::test]
async fn a_new_text_or_a_new_consent_is_no_repeat(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let maria = known(&app, firm_id, &admin).await?;
    let page = format!("/erp/crm/contacts/{}", maria.id);
    let first = json!({ "existing_contact_id": maria.id });
    type_lead(&app, &admin, first).await.assert_redirect_to(&page);
    assert_eq!(matters(firm_id, maria.id).await?, 2);

    let other = json!({ "existing_contact_id": maria.id, "subject": "Inventário" });
    type_lead(&app, &admin, other).await.assert_redirect_to(&page);
    assert_eq!(matters(firm_id, maria.id).await?, 3);
    let with_consent = json!({
        "existing_contact_id": maria.id,
        "newsletter": true,
        "channel": "telefone",
        "consent_text_version": "2026-12-04.v1",
    });
    for _ in 0..2 {
        type_lead(&app, &admin, with_consent.clone())
            .await
            .assert_redirect_to(&page);
    }
    assert_eq!(matters(firm_id, maria.id).await?, 4);
    let consents = query!("SELECT count(*) FROM contact_consents WHERE contact_id = {maria.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(consents, Some(1));
    Ok(())
}

/// By trying IDs a member must not learn which contact has a phone or an e-mail.
#[laravel::test]
async fn a_choice_without_access_to_contacts_is_ignored(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let maria = known(&app, firm_id, &admin).await?;
    let unrelated = create!(Contact::factory() { firm_id }).await?;
    let typist = typist_without_access(firm_id).await?;

    let undecided = type_lead(&app, &typist, json!({})).await;
    assert_asked(&undecided);
    for id in [maria.id, unrelated.id, i64::MAX] {
        let tried = type_lead(&app, &typist, json!({ "existing_contact_id": id })).await;
        assert_eq!((tried.status(), tried.text()), (undecided.status(), undecided.text()));
    }
    assert_eq!(matters(firm_id, maria.id).await?, 1);

    // Nobody has the typed data: a new lead, and the redirect tells nothing about the ID.
    let unknown = json!({ "existing_contact_id": maria.id, "email": "nova@example.test", "phone": "(11) 95555-4444" });
    type_lead(&app, &typist, unknown)
        .await
        .assert_redirect_to("/erp/crm/contacts");
    assert_eq!(matters(firm_id, maria.id).await?, 1);
    Ok(())
}

#[laravel::test]
async fn a_choice_without_the_typed_data_is_refused(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let maria = known(&app, firm_id, &admin).await?;
    let before = contacts_of(firm_id).await?;

    let changed = json!({ "existing_contact_id": maria.id, "email": "nova@example.test", "phone": "(11) 95555-4444" });
    let response = type_lead(&app, &admin, changed).await;

    assert_asked(&response);
    assert_eq!(response.json()["errors"]["known_contact"][0], CHANGED);
    assert_eq!(
        (contacts_of(firm_id).await?, matters(firm_id, maria.id).await?),
        (before, 1)
    );
    Ok(())
}

#[laravel::test]
async fn a_contact_of_another_firm_cannot_be_chosen(app: Application) -> laravel::Result<()> {
    let (firm_id, admin) = (seed().await?, member("admin").await?);
    let other_firm = create!(Firm::factory() {}).await?;
    let foreign = create!(Contact::factory() {
        firm_id: other_firm.id,
        name: "Cliente Alheio".to_string(),
        email: Some(EMAIL.to_string()),
        phone: Some(PHONE.to_string()),
    })
    .await?;
    let before = contacts_of(firm_id).await?;

    let response = type_lead(&app, &admin, json!({ "existing_contact_id": foreign.id })).await;

    assert_asked(&response);
    assert_eq!(response.json()["errors"]["known_contact"][0], CHANGED);
    assert!(!response.text().contains("Alheio"));
    assert_eq!(contacts_of(firm_id).await?, before);
    let anywhere = query!("SELECT count(*) FROM opportunities WHERE contact_id = {foreign.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(anywhere, Some(0));
    Ok(())
}
