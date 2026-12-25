//! Notices about what clients and visitors did (#519): the right people hear of it, and the text names nobody.

use app::mail::OutboxPlainMail;
use app::models::{CaseMember, Contact, DataSubjectRequest, InAppNotification, User};
use app::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender};
use app::services::lgpd_requests;
use app::services::mail_outbox::DeliverMailOutbox;
use app::services::notifications::client_activity::{notify_client_upload, notify_lgpd_request};
use laravel::db;
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, member_with_permissions, seeded_firm, seeded_user};

use super::{create_unsealed_case, outbox_count_for_user, set_delivery_mode};

const SECRET: &str = "Investigação da Marina Lopes";

async fn notices(firm_id: i64, user: &User, kind: &str) -> laravel::Result<Vec<InAppNotification>> {
    InAppNotification::query()
        .filter(
            InAppNotification::firm_id.eq(firm_id)
                & InAppNotification::user_id.eq(user.id)
                & InAppNotification::kind.eq(kind),
        )
        .get()
        .await
}

#[laravel::test(app = app::testing::create)]
async fn a_client_upload_reaches_the_responsible_lawyer_without_naming_the_case(
    _app: Application,
) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let (lawyer, admin) = (seeded_user(LAWYER_EMAIL).await?, seeded_user(ADMIN_EMAIL).await?);
    set_delivery_mode(firm.id, lawyer.id, "email").await?;
    let mail = mail::fake();
    let mut legal_case = create_unsealed_case(&firm, &lawyer, SECRET).await?;
    update!(legal_case {
        confidentiality_level: "confidencial".to_owned()
    })
    .await?;

    notify_client_upload(&legal_case, 71).await;
    notify_client_upload(&legal_case, 71).await;
    let stored = notices(firm.id, &lawyer, "client_upload").await?;
    assert_eq!(stored.len(), 1, "one notice per file");
    assert!(notices(firm.id, &admin, "client_upload").await?.is_empty());

    DeliverMailOutbox::default().handle().await?;
    let sent = mail.sent::<OutboxPlainMail>();
    assert_eq!(sent.len(), 1);
    let (subject, body) = (&sent[0].mailable().subject, &sent[0].mailable().body);
    for text in [subject.as_str(), body.as_str()] {
        assert!(!text.contains("Marina") && !text.contains(SECRET), "{text}");
    }

    // Without a responsible lawyer, those who manage the firm hear of it.
    update!(legal_case {
        responsible_user_id: None::<i64>
    })
    .await?;
    notify_client_upload(&legal_case, 72).await;
    assert_eq!(notices(firm.id, &admin, "client_upload").await?.len(), 1);
    Ok(())
}

/// Administrators may not see a confidential case, so its team hears of the file when nobody is responsible for it.
#[laravel::test(app = app::testing::create)]
async fn without_a_responsible_lawyer_the_team_hears_of_an_upload(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let (lawyer, admin) = (seeded_user(LAWYER_EMAIL).await?, seeded_user(ADMIN_EMAIL).await?);
    let colleague = member_with_permissions(&firm, &["law.cases.view"]).await?;
    let mut legal_case = create_unsealed_case(&firm, &lawyer, SECRET).await?;
    update!(legal_case {
        confidentiality_level: "confidencial".to_owned(),
        responsible_user_id: None::<i64>,
    })
    .await?;
    CaseMember::add(firm.id, legal_case.id, colleague.id, Some(lawyer.id)).await?;

    notify_client_upload(&legal_case, 73).await;
    assert_eq!(notices(firm.id, &colleague, "client_upload").await?.len(), 1);
    for other in [&lawyer, &admin] {
        assert!(notices(firm.id, other, "client_upload").await?.is_empty());
    }

    // A responsible lawyer who left the firm does not keep the notice from the team.
    update!(legal_case {
        responsible_user_id: Some(lawyer.id)
    })
    .await?;
    db::query!("UPDATE firm_user SET active = false WHERE firm_id = {firm.id} AND user_id = {lawyer.id}")
        .update()
        .await?;
    notify_client_upload(&legal_case, 74).await;
    assert_eq!(notices(firm.id, &colleague, "client_upload").await?.len(), 2);
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn a_member_can_switch_these_notices_off(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    let legal_case = create_unsealed_case(&firm, &lawyer, SECRET).await?;
    let mut preferences = app::services::notifications::preferences_for_user(firm.id, lawyer.id).await?;
    preferences.notify_client_activity = false;
    app::services::notifications::upsert_preferences(firm.id, lawyer.id, &preferences).await?;
    notify_client_upload(&legal_case, 73).await;
    assert!(notices(firm.id, &lawyer, "client_upload").await?.is_empty());
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn a_portal_lgpd_request_reaches_whoever_answers_them(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let handler = member_with_permissions(&firm, &["lgpd.gerir"]).await?;
    let bystander = member_with_permissions(&firm, &["crm.contacts.view"]).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id, name: "Marina Lopes" }).await?;
    let request: DataSubjectRequest = lgpd_requests::create_portal_request(firm.id, contact.id, "acesso").await?;
    notify_lgpd_request(&request).await;
    let stored = notices(firm.id, &handler, "lgpd_request").await?;
    assert_eq!(stored.len(), 1);
    assert_eq!(
        stored[0].link_url.as_deref(),
        Some(format!("/adm/lgpd/{}", request.id).as_str())
    );
    assert!(notices(firm.id, &bystander, "lgpd_request").await?.is_empty());
    Ok(())
}

async fn write_from_the_website(firm_id: i64) -> laravel::Result<i64> {
    let outcome = channel_capture::capture(
        firm_id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some("Marina Lopes".to_owned()),
            email: Some("marina@example.test".to_owned()),
            email_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("contact_form".to_owned()),
            subject: Some(SECRET.to_owned()),
            privacy_acknowledged: true,
            ..Default::default()
        },
    )
    .await?;
    Ok(outcome.contact_id)
}

#[laravel::test(app = app::testing::create)]
async fn a_website_lead_reaches_the_managers_and_then_the_responsible_member(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let (lawyer, admin) = (seeded_user(LAWYER_EMAIL).await?, seeded_user(ADMIN_EMAIL).await?);
    let contact_id = write_from_the_website(firm.id).await?;
    assert_eq!(notices(firm.id, &admin, "website_contact").await?.len(), 1);
    assert!(notices(firm.id, &lawyer, "website_contact").await?.is_empty());

    db::query!(
        "UPDATE opportunities SET responsible_member_id =
             (SELECT id FROM firm_user WHERE firm_id = {firm.id} AND user_id = {lawyer.id})
         WHERE firm_id = {firm.id} AND contact_id = {contact_id}"
    )
    .update()
    .await?;
    write_from_the_website(firm.id).await?;
    let stored = notices(firm.id, &lawyer, "website_contact").await?;
    assert_eq!(stored.len(), 1);
    assert_eq!(
        notices(firm.id, &admin, "website_contact").await?.len(),
        1,
        "no second notice"
    );
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn a_suspended_member_gets_no_notice(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let (lawyer, admin) = (seeded_user(LAWYER_EMAIL).await?, seeded_user(ADMIN_EMAIL).await?);
    let handler = member_with_permissions(&firm, &["lgpd.gerir"]).await?;
    let legal_case = create_unsealed_case(&firm, &lawyer, SECRET).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id, name: "Marina Lopes" }).await?;
    for user in [&lawyer, &handler] {
        db::query!("UPDATE firm_user SET status = 'suspenso' WHERE firm_id = {firm.id} AND user_id = {user.id}")
            .update()
            .await?;
    }
    notify_client_upload(&legal_case, 74).await;
    assert!(notices(firm.id, &lawyer, "client_upload").await?.is_empty());
    assert_eq!(
        notices(firm.id, &admin, "client_upload").await?.len(),
        1,
        "somebody hears of it"
    );
    let request = lgpd_requests::create_portal_request(firm.id, contact.id, "acesso").await?;
    notify_lgpd_request(&request).await;
    assert!(notices(firm.id, &handler, "lgpd_request").await?.is_empty());
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn website_contacts_cause_one_email_in_ten_minutes_and_a_notice_each(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    set_delivery_mode(firm.id, admin.id, "email").await?;
    let _mail = mail::fake();
    for _ in 0..3 {
        write_from_the_website(firm.id).await?;
    }
    assert_eq!(notices(firm.id, &admin, "website_contact").await?.len(), 3);
    assert_eq!(outbox_count_for_user(firm.id, admin.id).await?, 1);
    app.travel(11.minutes());
    write_from_the_website(firm.id).await?;
    assert_eq!(notices(firm.id, &admin, "website_contact").await?.len(), 4);
    assert_eq!(outbox_count_for_user(firm.id, admin.id).await?, 2);
    Ok(())
}
