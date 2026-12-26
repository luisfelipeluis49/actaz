use crate::common::encrypted::text;
use app::jobs::{DeliverMailOutbox, SweepDeadlineReminders, SweepHearingReminders};
use app::mail::OutboxPlainMail;
use app::models::deadline_workflow::WorkflowStatus;
use app::models::filing_proof::NewFilingProof;
use app::models::legal_case::{CaseText, SEALED_TITLE};
use app::models::notification::DELIVERY_EMAIL;
use app::models::{
    CaseMember, Deadline, ExpertExamination, FirmUser, Hearing, InAppNotification, LegalCase, MailOutbox,
    NotificationPreference, Publication, PublicationDeadline, User,
};
use app::services::deadline_workflow;
use app::services::mail_outbox::{self, CATEGORY_NOTIFICATION, NewOutboxMail};
use app::services::publication_reviews::flag_derived_deadlines;
use app::services::{member_removal, stagnation};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil::date};

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, add_member, seeded_firm, seeded_profile, seeded_user};

use super::set_delivery_mode;

const SECRET_TITLE: &str = "Operação Secreta Sigilosa XYZ";
const SECRET_CNJ: &str = "0001234-56.2026.8.26.0100";
const SECRET_PARTY: &str = "Empresa Confidencial Ltda";
const SECRET_REASON: &str = "Motivo sigiloso da devolução";
const PREVIOUS_KEY: &str = "test-only-old-key-for-outbox-rot";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

fn assert_no_secret_leaked(text: &str) {
    assert!(!text.contains(SECRET_TITLE), "leaked title: {text}");
    assert!(!text.contains(SECRET_CNJ), "leaked CNJ: {text}");
    assert!(!text.contains(SECRET_PARTY), "leaked party: {text}");
    assert!(!text.contains(SECRET_REASON), "leaked reason: {text}");
}

async fn setup_sealed_case(firm_id: i64, allowed: &User, admin: &User) -> laravel::Result<LegalCase> {
    let mut sealed_case = create!(LegalCase {
        firm_id,
        responsible_user_id: Some(allowed.id),
        title: SECRET_TITLE.to_string(),
        status: "active".to_string(),
    })
    .await?;
    sealed_case
        .write_text(
            CaseText {
                title: SECRET_TITLE.to_string(),
                case_number: Some(SECRET_CNJ.to_string()),
                subject: Some("Assunto sigiloso".to_string()),
                opposing_party: Some(SECRET_PARTY.to_string()),
                description: None,
            },
            true,
        )
        .await?;
    CaseMember::add(firm_id, sealed_case.id, allowed.id, Some(admin.id)).await?;
    Ok(sealed_case)
}

async fn trigger_sealed_publication(firm_id: i64, case_id: i64, deadline_id: i64) -> laravel::Result<()> {
    let pub_row = create!(Publication::factory() {
        firm_id,
        legal_case_id: Some(case_id),
        source_id: "pub-sealed-1".to_string(),
        availability_date: date(2026, 12, 10),
        content_sha256: "d".repeat(64),
    })
    .await?;
    create!(PublicationDeadline {
        firm_id,
        publication_id: pub_row.id,
        deadline_id,
    })
    .await?;
    flag_derived_deadlines(&pub_row, &"c".repeat(64), true).await?;
    Ok(())
}

async fn trigger_sealed_events(
    firm_id: i64,
    sealed_case: &LegalCase,
    allowed: &User,
    admin: &User,
) -> laravel::Result<()> {
    let today = stagnation::sao_paulo_date(laravel::now().timestamp())?;
    let deadline = create!(Deadline {
        firm_id,
        legal_case_id: sealed_case.id,
        assignee_id: Some(allowed.id),
        kind: "procedural".to_string(),
        title: format!("Petição de {SECRET_TITLE}"),
        soft_deadline: today + 1.days(),
        fatal_deadline: today + 2.days(),
        workflow_status: Some(WorkflowStatus::InProgress),
    })
    .await?;
    trigger_sealed_publication(firm_id, sealed_case.id, deadline.id).await?;
    let proof = NewFilingProof {
        filed_at: laravel::now().timestamp(),
        protocol_number: "P-SEALED".to_string(),
        bytes: b"%PDF-1.4\n%sealed\n".to_vec(),
    };
    let filing = deadline_workflow::file(deadline, sealed_case, allowed, proof).await?;
    deadline_workflow::return_to_work(filing.deadline, admin, Some(filing.proof.id), SECRET_REASON.to_string()).await?;
    Ok(())
}

async fn trigger_sealed_sweeps(firm_id: i64, sealed_case: &LegalCase, allowed: &User) -> laravel::Result<()> {
    db::query!("UPDATE stagnation_rules SET days = 1 WHERE firm_id = {firm_id} AND practice_area IS NULL")
        .update()
        .await?;
    stagnation::sweep(laravel::now().timestamp() + (40 * 24).hours()).await?;
    create!(Hearing {
        firm_id,
        legal_case_id: sealed_case.id,
        responsible_user_id: Some(allowed.id),
        hearing_type: "instruction".to_string(),
        starts_at: laravel::now().timestamp() + 5.hours(),
        mode: "virtual".to_string(),
        status: "scheduled".to_string(),
    })
    .await?;
    create!(ExpertExamination {
        firm_id,
        legal_case_id: sealed_case.id,
        responsible_user_id: Some(allowed.id),
        expert_name: "Perito Secreto".to_string(),
        examination_at: Some(laravel::now().timestamp() + 5.hours()),
        status: "scheduled".to_string(),
    })
    .await?;
    SweepDeadlineReminders.handle().await?;
    SweepHearingReminders.handle().await?;
    Ok(())
}

async fn assert_outsider_empty(outsider_id: i64) -> laravel::Result<()> {
    let notifs = InAppNotification::query()
        .filter(InAppNotification::user_id.eq(outsider_id))
        .get()
        .await?;
    let mail_rows = MailOutbox::query()
        .filter(MailOutbox::recipient_user_id.eq(outsider_id))
        .get()
        .await?;
    assert!(notifs.is_empty());
    assert!(mail_rows.is_empty());
    Ok(())
}

async fn assert_allowed_redacted(allowed_id: i64) -> laravel::Result<usize> {
    let allowed_notifs = InAppNotification::query()
        .filter(InAppNotification::user_id.eq(allowed_id))
        .get()
        .await?;
    assert!(!allowed_notifs.is_empty());
    for n in &allowed_notifs {
        assert!(n.title.contains(SEALED_TITLE));
        assert_no_secret_leaked(&n.title);
        assert_no_secret_leaked(&n.body);
    }
    let outbox_rows = MailOutbox::query()
        .filter(MailOutbox::recipient_user_id.eq(allowed_id))
        .get()
        .await?;
    assert!(!outbox_rows.is_empty());
    for row in &outbox_rows {
        assert_no_secret_leaked(text(&row.subject_encrypted));
        assert_no_secret_leaked(text(&row.body_encrypted));
    }
    Ok(outbox_rows.len())
}

#[laravel::test(app = app::testing::create)]
async fn sealed_case_redacts_all_notifications_and_blocks_unauthorized_users(_app: Application) -> laravel::Result<()> {
    let fake_mail = mail::fake();
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let allowed = seeded_user(LAWYER_EMAIL).await?;
    let outsider = User::factory().create().await?;
    add_member(&firm, &outsider, seeded_profile("AutonomousLawyer").await?.id).await?;
    set_delivery_mode(firm.id, allowed.id, DELIVERY_EMAIL).await?;
    set_delivery_mode(firm.id, outsider.id, DELIVERY_EMAIL).await?;

    let sealed_case = setup_sealed_case(firm.id, &allowed, &admin).await?;
    trigger_sealed_events(firm.id, &sealed_case, &allowed, &admin).await?;
    trigger_sealed_sweeps(firm.id, &sealed_case, &allowed).await?;

    assert_outsider_empty(outsider.id).await?;
    let expected_mails = assert_allowed_redacted(allowed.id).await?;
    DeliverMailOutbox::default().handle().await?;
    let sent = fake_mail.sent::<OutboxPlainMail>();
    assert_eq!(sent.len(), expected_mails);
    for msg in &sent {
        assert_no_secret_leaked(&msg.mailable().subject);
        assert_no_secret_leaked(&msg.mailable().body);
    }
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn sealed_rotate_keys_rotates_mail_outbox_ciphertexts(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let previous = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let (email, subject, body) = (
        previous.encrypt_string("rotacao@example.com")?,
        previous.encrypt_string("Assunto antigo")?,
        previous.encrypt_string("Corpo antigo")?,
    );
    let now = laravel::now().timestamp();
    let id = db::query!(
        "INSERT INTO mail_outbox (
            firm_id, recipient_email_encrypted, subject_encrypted, body_encrypted,
            category, status, attempts, max_attempts, next_attempt_at, created_at, updated_at
        )
        VALUES ({firm.id}, {email}, {subject}, {body}, 'notification', 'pending', 0, 5, {now}, {now}, {now})
        RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    assert!(
        MailOutbox::find_or_fail(id)
            .await?
            .recipient_email_encrypted
            .uses_previous_key()
    );
    app.command("sealed:rotate-keys").await.assert_successful();

    let after = MailOutbox::find_or_fail(id).await?;
    assert!(!after.recipient_email_encrypted.uses_previous_key());
    assert!(!after.subject_encrypted.uses_previous_key());
    assert!(!after.body_encrypted.uses_previous_key());
    assert_eq!(text(&after.recipient_email_encrypted), "rotacao@example.com");
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn member_removal_deletes_preferences_notifications_and_outbox(_app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let member_user = User::factory().create().await?;
    add_member(&firm, &member_user, seeded_profile("AutonomousLawyer").await?.id).await?;
    set_delivery_mode(firm.id, member_user.id, DELIVERY_EMAIL).await?;
    InAppNotification::notify(firm.id, member_user.id, "test", "T", "B", None).await?;
    mail_outbox::enqueue(NewOutboxMail {
        firm_id: firm.id,
        recipient_user_id: Some(member_user.id),
        recipient_email: member_user.email.clone(),
        subject: "S".to_string(),
        text_body: "B".to_string(),
        category: CATEGORY_NOTIFICATION.to_string(),
        dedupe_key: None,
    })
    .await?;

    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm.id) & FirmUser::user_id.eq(member_user.id))
        .first_or_fail()
        .await?;
    member_removal::remove(membership.user_id, &membership, &Default::default()).await?;

    let pref = NotificationPreference::query()
        .filter(NotificationPreference::user_id.eq(member_user.id))
        .first()
        .await?;
    let notifs = InAppNotification::query()
        .filter(InAppNotification::user_id.eq(member_user.id))
        .get()
        .await?;
    let outbox = MailOutbox::query()
        .filter(MailOutbox::recipient_user_id.eq(member_user.id))
        .get()
        .await?;
    assert!(pref.is_none() && notifs.is_empty() && outbox.is_empty());
    Ok(())
}
