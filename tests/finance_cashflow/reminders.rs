use super::{account, contact, setup, title};
use crate::common::finance::{category, member_id};
use app::jobs::SweepCollectionReminders;
use app::models::{Firm, LegalCase, Task, User};
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

const SEALED_CASE_NUMBER: &str = "4000001-11.2027.8.26.0100";

#[laravel::test]
async fn reminders_schedule_slots_create_safe_outbox_and_idempotent_tasks(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET phone='+551133334444' WHERE id={firm.id}")
        .update()
        .await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let title_id = seed_partially_paid_title(&firm, &admin, fees).await?;
    let no_contact_title = seed_no_contact_title(&firm, &admin, fees).await?;
    let custom_schedule_title = seed_custom_schedule_title(&firm, &admin, fees).await?;
    assert_default_schedule_and_validation(&firm, &admin, title_id).await?;
    assert_weekend_reminder_moves_to_monday(&firm, &admin, fees).await?;
    assert_remote_timezone_slot(&firm, &admin, fees).await?;
    assert_holiday_reminder_moves(&firm, &admin, fees).await?;
    let (case_title, private_contact) = seed_sealed_case_title(&firm, &admin, &supervised, fees).await?;
    let channels = vec!["email".to_owned()];
    finance_collection::save_reminders(
        firm.id,
        no_contact_title,
        &[0],
        &channels,
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    sweep_twice(&app).await;
    assert_no_contact_and_custom_pending(&firm, no_contact_title, custom_schedule_title).await?;
    assert_case_outbox_is_redacted(&firm, title_id, case_title, private_contact).await?;
    resave_reminders(&firm, &admin, title_id).await?;
    sweep_twice(&app).await;
    assert_outbox_totals(&firm, title_id).await?;
    assert_task_routing(&firm, title_id, case_title, no_contact_title, supervised.id).await?;
    app.travel_to("2027-03-17T12:01:00Z".parse::<Timestamp>()?);
    sweep_twice(&app).await;
    assert_no_task_for_title(&firm, custom_schedule_title).await?;
    app.travel_to("2027-04-09T12:01:00Z".parse::<Timestamp>()?);
    sweep_twice(&app).await;
    assert_escalation_task(&firm, custom_schedule_title).await?;
    Ok(())
}

async fn seed_partially_paid_title(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<i64> {
    let contact_id = contact(firm.id, "Cliente Cobrança", true, true).await?;
    let title_id = title(
        firm.id,
        admin,
        "receber",
        fees,
        50_000,
        "2027-02-08",
        Some(contact_id),
        None,
        "Fatura de honorários",
        Some("DOC-48"),
        None,
    )
    .await?;
    let settlement_account = account(firm.id, admin, "Conta cobrança parcial").await?;
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id: settlement_account,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-02-09",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(title_id)
}

async fn seed_no_contact_title(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<i64> {
    receivable_title(firm, admin, fees, 12_000, "2027-02-08", None, "Sem contato associado").await
}

async fn seed_custom_schedule_title(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<i64> {
    let custom_schedule_contact = contact(firm.id, "Cliente Agenda Customizada", true, false).await?;
    let custom_schedule_title = receivable_title(
        firm,
        admin,
        fees,
        12_000,
        "2027-03-10",
        Some(custom_schedule_contact),
        "Agenda customizada",
    )
    .await?;
    let channels = vec!["email".to_owned()];
    finance_collection::save_reminders(
        firm.id,
        custom_schedule_title,
        &[-30],
        &channels,
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    Ok(custom_schedule_title)
}

async fn assert_default_schedule_and_validation(firm: &Firm, admin: &User, title_id: i64) -> laravel::Result<()> {
    let defaults = query!("SELECT count(*) FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    // 5 e-mail offsets (D-2..D+30) + 1 WhatsApp offset (D-2 only, per ADR 0057 / #437).
    assert_eq!(defaults, 6);
    assert_invalid_offsets_rejected(firm, admin, title_id).await;
    let offsets = [-2, 3, 7, 15, 30];
    let channels = vec!["email".to_owned()];
    finance_collection::save_reminders(firm.id, title_id, &offsets, &channels, "America/Sao_Paulo", admin.id).await?;
    let reminder_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={title_id} AND action='finance.collection_reminders.saved'")
        .scalar::<serde_json::Value>()
        .await?
        .unwrap();
    assert_eq!(reminder_audit, json!({"kind":"receber"}));
    Ok(())
}

async fn assert_invalid_offsets_rejected(firm: &Firm, admin: &User, title_id: i64) {
    let channels = vec!["email".to_owned()];
    assert!(
        finance_collection::save_reminders(
            firm.id,
            title_id,
            &[0, 1, 2, 3, 4, 5],
            &channels,
            "America/Sao_Paulo",
            admin.id
        )
        .await
        .is_err()
    );
    assert!(
        finance_collection::save_reminders(firm.id, title_id, &[3, 3], &channels, "America/Sao_Paulo", admin.id)
            .await
            .is_err()
    );
    assert!(
        finance_collection::save_reminders(firm.id, title_id, &[31], &channels, "America/Sao_Paulo", admin.id)
            .await
            .is_err()
    );
}

async fn seed_slot_title(
    firm: &Firm,
    admin: &User,
    fees: i64,
    contact_name: &str,
    description: &str,
    due_on: &str,
) -> laravel::Result<i64> {
    let contact_id = contact(firm.id, contact_name, true, false).await?;
    receivable_title(firm, admin, fees, 100, due_on, Some(contact_id), description).await
}

async fn receivable_title(
    firm: &Firm,
    admin: &User,
    fees: i64,
    amount_cents: i64,
    due_on: &str,
    contact_id: Option<i64>,
    description: &str,
) -> laravel::Result<i64> {
    title(
        firm.id,
        admin,
        "receber",
        fees,
        amount_cents,
        due_on,
        contact_id,
        None,
        description,
        None,
        None,
    )
    .await
}

async fn assert_weekend_reminder_moves_to_monday(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<()> {
    let channels = vec!["email".to_owned()];
    let weekend_title = seed_slot_title(firm, admin, fees, "Cliente Fim Semana", "Fim de semana", "2027-03-06").await?;
    finance_collection::save_reminders(firm.id, weekend_title, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    let weekend_slot = query!("SELECT (scheduled_at AT TIME ZONE 'America/Sao_Paulo')::text FROM collection_reminders WHERE firm_id={firm.id} AND title_id={weekend_title} AND offset_days=0 AND channel='email'")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(weekend_slot.starts_with("2027-03-08 09:00:00"));
    Ok(())
}

async fn assert_remote_timezone_slot(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<()> {
    let channels = vec!["email".to_owned()];
    let remote_timezone_title =
        seed_slot_title(firm, admin, fees, "Cliente Fuso Remoto", "Fuso remoto", "2027-03-10").await?;
    finance_collection::save_reminders(
        firm.id,
        remote_timezone_title,
        &[0],
        &channels,
        "America/Los_Angeles",
        admin.id,
    )
    .await?;
    let remote_timezone_slot = query!("SELECT (scheduled_at AT TIME ZONE 'America/Los_Angeles')::text FROM collection_reminders WHERE firm_id={firm.id} AND title_id={remote_timezone_title} AND offset_days=0 AND channel='email'")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(remote_timezone_slot.starts_with("2027-03-10 09:00:00"));
    Ok(())
}

async fn assert_holiday_reminder_moves(firm: &Firm, admin: &User, fees: i64) -> laravel::Result<()> {
    let channels = vec!["email".to_owned()];
    let holiday_title = seed_slot_title(firm, admin, fees, "Cliente Feriado", "Feriado", "2027-01-01").await?;
    finance_collection::save_reminders(firm.id, holiday_title, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    let holiday_slot = query!("SELECT (scheduled_at AT TIME ZONE 'America/Sao_Paulo')::text FROM collection_reminders WHERE firm_id={firm.id} AND title_id={holiday_title} AND offset_days=0 AND channel='email'")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(holiday_slot.starts_with("2027-01-04 09:00:00"));
    Ok(())
}

async fn seal_case(firm: &Firm, admin: &User, supervised: &User) -> laravel::Result<i64> {
    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso fechado confidencial",
        case_number: Some(SEALED_CASE_NUMBER.to_owned()),
        subject: Some("Objeto que não pode ser enviado".to_owned()),
        opposing_party: Some("Parte contrária confidencial".to_owned()),
        responsible_user_id: Some(supervised.id),
    })
    .await?;
    sealed_case.seal(admin.id).await?;
    Ok(sealed_case.id)
}

async fn seed_sealed_case_title(firm: &Firm, admin: &User, lawyer: &User, fees: i64) -> laravel::Result<(i64, i64)> {
    let case_id = seal_case(firm, admin, lawyer).await?;
    let private_contact = contact(firm.id, "Cliente Sigiloso", true, false).await?;
    let case_title = title(
        firm.id,
        admin,
        "receber",
        fees,
        75_000,
        "2027-02-08",
        Some(private_contact),
        Some(case_id),
        SEALED_CASE_NUMBER,
        Some(SEALED_CASE_NUMBER),
        None,
    )
    .await?;
    let channels = vec!["email".to_owned()];
    finance_collection::save_reminders(firm.id, case_title, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    Ok((case_title, private_contact))
}

async fn sweep_twice(app: &Application) {
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
}

async fn assert_no_contact_and_custom_pending(
    firm: &Firm,
    no_contact_title: i64,
    custom_schedule_title: i64,
) -> laravel::Result<()> {
    assert_no_task_for_title(firm, custom_schedule_title).await?;
    assert_eq!(
        query!("SELECT status FROM collection_reminders WHERE firm_id={firm.id} AND title_id={no_contact_title} AND channel='email'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("sem_destinatario")
    );
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={no_contact_title}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}

async fn assert_case_outbox_is_redacted(
    firm: &Firm,
    title_id: i64,
    case_title: i64,
    private_contact: i64,
) -> laravel::Result<()> {
    let outbox = query!("SELECT title_id,contact_id,channel,subject,body,status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={case_title}")
        .select_one_as::<(i64,i64,String,String,String,String)>()
        .await?
        .unwrap();
    // `case_title` was due 2027-02-08 (30 days before 2027-03-10), so sweep records it as backlog_expirado (#437).
    assert_eq!(
        (outbox.0, outbox.1, outbox.2.as_str(), outbox.5.as_str()),
        (case_title, private_contact, "email", "cancelado")
    );
    assert!(outbox.3.contains(&case_title.to_string()));
    assert!(outbox.3.contains("Ref. 02/2027"));
    assert!(outbox.4.contains(&firm.name));
    assert!(!outbox.3.contains(SEALED_CASE_NUMBER) && !outbox.4.contains(SEALED_CASE_NUMBER));
    assert!(!outbox.4.contains("Objeto que não pode ser enviado"));
    assert!(!outbox.4.contains("Parte contrária confidencial"));
    let partial_body =
        query!("SELECT body FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id} LIMIT 1")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(partial_body.contains("R$ 400,00"));
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        5
    );
    Ok(())
}

async fn resave_reminders(firm: &Firm, admin: &User, title_id: i64) -> laravel::Result<()> {
    let offsets = [-2, 3, 7, 15, 30];
    let channels = vec!["email".to_owned()];
    let old_reminder = query!("SELECT id FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id} AND active=true ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    finance_collection::save_reminders(firm.id, title_id, &offsets, &channels, "America/Sao_Paulo", admin.id).await?;
    assert_eq!(
        query!("SELECT active FROM collection_reminders WHERE firm_id={firm.id} AND id={old_reminder}")
            .scalar::<bool>()
            .await?,
        Some(false)
    );
    assert_eq!(
        query!(
            "SELECT count(*) FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id} AND active=true"
        )
        .scalar::<i64>()
        .await?
        .unwrap(),
        5
    );
    Ok(())
}

async fn assert_outbox_totals(firm: &Firm, title_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        10
    );
    // Only the D+30 reminder (due 2027-03-10) is within the 48-business-hour window; D-2..D+15 expire as backlog_expirado.
    assert_eq!(
        query!(
            "SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id} AND status='pendente'"
        )
        .scalar::<i64>()
        .await?
        .unwrap(),
        1
    );
    Ok(())
}

async fn assert_task_routing(
    firm: &Firm,
    title_id: i64,
    case_title: i64,
    no_contact_title: i64,
    supervised_id: i64,
) -> laravel::Result<()> {
    assert_eq!(
        query!(
            "SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND collection_title_id IN ({title_id},{case_title},{no_contact_title})"
        )
        .scalar::<i64>()
        .await?
        .unwrap(),
        2
    );
    assert_no_task_for_title(firm, title_id).await?;
    let lawyer_assignee =
        query!("SELECT assignee_id FROM tasks WHERE firm_id={firm.id} AND collection_title_id={case_title}")
            .scalar::<Option<i64>>()
            .await?
            .unwrap();
    let no_contact_assignee =
        query!("SELECT assignee_id FROM tasks WHERE firm_id={firm.id} AND collection_title_id={no_contact_title}")
            .scalar::<Option<i64>>()
            .await?
            .unwrap();
    assert!(no_contact_assignee.is_some());
    assert_eq!(lawyer_assignee, Some(supervised_id));
    assert_eq!(
        Task::query()
            .filter(Task::collection_title_id.eq(case_title))
            .count()
            .await?,
        1
    );
    Ok(())
}

async fn assert_no_task_for_title(firm: &Firm, title_id: i64) -> laravel::Result<()> {
    assert_eq!(
        query!("SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND collection_title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}

async fn assert_escalation_task(firm: &Firm, custom_schedule_title: i64) -> laravel::Result<()> {
    let escalation = query!(
        "SELECT title,due_on::text FROM tasks WHERE firm_id={firm.id} AND collection_title_id={custom_schedule_title}"
    )
    .select_one_as::<(String, String)>()
    .await?
    .unwrap();
    assert_eq!(
        escalation,
        ("Cobrança: título vencido há 30 dias".into(), "2027-04-09".into())
    );
    Ok(())
}

/// A closed case keeps the lawyer who left the firm. The collection task needs somebody who is still there (#519).
#[laravel::test]
async fn a_collection_task_never_goes_to_a_removed_lawyer(app: Application) -> laravel::Result<()> {
    let (firm, admin, ..) = setup().await?;
    app.travel_to("2027-02-08T12:00:00Z".parse::<Timestamp>()?);
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let contact_id = contact(firm.id, "Cliente de caso encerrado", true, false).await?;
    let title_id = receivable_title(
        &firm,
        &admin,
        fees,
        12_000,
        "2027-02-08",
        Some(contact_id),
        "Honorários finais",
    )
    .await?;
    let gone = create!(User::factory() {}).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, responsible_user_id: Some(gone.id) }).await?;
    query!("UPDATE finance_title_links SET legal_case_id={case.id} WHERE firm_id={firm.id} AND title_id={title_id}")
        .update()
        .await?;
    app.travel_to("2027-03-17T12:01:00Z".parse::<Timestamp>()?);
    sweep_twice(&app).await;
    let assignee = query!("SELECT assignee_id FROM tasks WHERE firm_id={firm.id} AND collection_title_id={title_id}")
        .scalar::<Option<i64>>()
        .await?;
    assert_eq!(assignee, Some(Some(admin.id)));
    Ok(())
}
