use super::{account, contact, setup, title};
use crate::common::finance::{category, member_id};
use app::jobs::SweepCollectionReminders;
use app::models::{LegalCase, Task};
use app::services::{finance, finance_collection};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

#[laravel::test]
async fn reminders_schedule_slots_create_safe_outbox_and_idempotent_tasks(app: Application) -> laravel::Result<()> {
    let (firm, admin, supervised, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    query!("UPDATE firms SET phone='+551133334444' WHERE id={firm.id}")
        .update()
        .await?;
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let contact_id = contact(firm.id, "Cliente Cobrança", true, true).await?;
    let title_id = title(
        firm.id,
        &admin,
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
    let settlement_account = account(firm.id, &admin, "Conta cobrança parcial").await?;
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
    let no_contact_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        12_000,
        "2027-02-08",
        None,
        None,
        "Sem contato associado",
        None,
        None,
    )
    .await?;
    let custom_schedule_contact = contact(firm.id, "Cliente Agenda Customizada", true, false).await?;
    let custom_schedule_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        12_000,
        "2027-03-10",
        Some(custom_schedule_contact),
        None,
        "Agenda customizada",
        None,
        None,
    )
    .await?;
    finance_collection::save_reminders(
        firm.id,
        custom_schedule_title,
        &[-30],
        &["email".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    let defaults = query!("SELECT count(*) FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_eq!(defaults, 10);
    let offsets = [-2, 3, 7, 15, 30];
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
    finance_collection::save_reminders(firm.id, title_id, &offsets, &channels, "America/Sao_Paulo", admin.id).await?;
    let reminder_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={title_id} AND action='finance.collection_reminders.saved'")
        .scalar::<serde_json::Value>()
        .await?
        .unwrap();
    assert_eq!(reminder_audit, json!({"kind":"receber"}));

    let weekend_contact = contact(firm.id, "Cliente Fim Semana", true, false).await?;
    let weekend_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        100,
        "2027-03-06",
        Some(weekend_contact),
        None,
        "Fim de semana",
        None,
        None,
    )
    .await?;
    finance_collection::save_reminders(firm.id, weekend_title, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    let weekend_slot = query!("SELECT (scheduled_at AT TIME ZONE 'America/Sao_Paulo')::text FROM collection_reminders WHERE firm_id={firm.id} AND title_id={weekend_title} AND offset_days=0 AND channel='email'")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(weekend_slot.starts_with("2027-03-08 09:00:00"));

    let remote_timezone_contact = contact(firm.id, "Cliente Fuso Remoto", true, false).await?;
    let remote_timezone_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        100,
        "2027-03-10",
        Some(remote_timezone_contact),
        None,
        "Fuso remoto",
        None,
        None,
    )
    .await?;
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

    let holiday_contact = contact(firm.id, "Cliente Feriado", true, false).await?;
    let holiday_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        100,
        "2027-01-01",
        Some(holiday_contact),
        None,
        "Feriado",
        None,
        None,
    )
    .await?;
    finance_collection::save_reminders(firm.id, holiday_title, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    let holiday_slot = query!("SELECT (scheduled_at AT TIME ZONE 'America/Sao_Paulo')::text FROM collection_reminders WHERE firm_id={firm.id} AND title_id={holiday_title} AND offset_days=0 AND channel='email'")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(holiday_slot.starts_with("2027-01-04 09:00:00"));

    let case_number = "4000001-11.2027.8.26.0100";
    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso fechado confidencial",
        case_number: Some(case_number.to_owned()),
        subject: Some("Objeto que não pode ser enviado".to_owned()),
        opposing_party: Some("Parte contrária confidencial".to_owned()),
        responsible_user_id: Some(supervised.id),
    })
    .await?;
    sealed_case.seal(admin.id).await?;
    let private_contact = contact(firm.id, "Cliente Sigiloso", true, false).await?;
    let case_title = title(
        firm.id,
        &admin,
        "receber",
        fees,
        75_000,
        "2027-02-08",
        Some(private_contact),
        Some(sealed_case.id),
        case_number,
        Some(case_number),
        None,
    )
    .await?;
    finance_collection::save_reminders(firm.id, case_title, &[0], &channels, "America/Sao_Paulo", admin.id).await?;
    finance_collection::save_reminders(
        firm.id,
        no_contact_title,
        &[0],
        &channels,
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;

    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND collection_title_id={custom_schedule_title}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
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
    let outbox = query!("SELECT title_id,contact_id,channel,subject,body,status FROM collection_outbox WHERE firm_id={firm.id} AND title_id={case_title}")
        .select_one_as::<(i64,i64,String,String,String,String)>()
        .await?
        .unwrap();
    assert_eq!(
        (outbox.0, outbox.1, outbox.2.as_str(), outbox.5.as_str()),
        (case_title, private_contact, "email", "pendente")
    );
    assert!(outbox.3.contains(&case_title.to_string()));
    assert!(outbox.3.contains("Ref. 02/2027"));
    assert!(outbox.4.contains(&firm.name));
    assert!(!outbox.3.contains(case_number) && !outbox.4.contains(case_number));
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
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        10
    );
    assert_eq!(query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id} AND status='pendente'").scalar::<i64>().await?.unwrap(), 5);
    assert_eq!(
        query!(
            "SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND collection_title_id IN ({title_id},{case_title},{no_contact_title})"
        )
        .scalar::<i64>()
        .await?
        .unwrap(),
        2
    );
    assert_eq!(
        query!("SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND collection_title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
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
    assert_eq!(lawyer_assignee, Some(supervised.id));
    assert_eq!(
        Task::query()
            .filter(Task::collection_title_id.eq(case_title))
            .count()
            .await?,
        1
    );
    app.travel_to("2027-03-17T12:01:00Z".parse::<Timestamp>()?);
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT count(*) FROM tasks WHERE firm_id={firm.id} AND collection_title_id={custom_schedule_title}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    app.travel_to("2027-04-09T12:01:00Z".parse::<Timestamp>()?);
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(SweepCollectionReminders).await.assert_succeeded();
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

#[laravel::test]
async fn undoing_a_full_settlement_reactivates_future_unsent_reminders(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>()?);
    let fees = category(firm.id, "honorarios_contratuais").await?;
    let contact_id = contact(firm.id, "Cliente que reabriu", true, false).await?;
    let title_id = title(
        firm.id,
        &admin,
        "receber",
        fees,
        10_000,
        "2027-03-20",
        Some(contact_id),
        None,
        "Título reaberto",
        None,
        Some(account(firm.id, &admin, "Conta reabertura").await?),
    )
    .await?;
    finance_collection::save_reminders(
        firm.id,
        title_id,
        &[30],
        &["email".to_owned()],
        "America/Sao_Paulo",
        admin.id,
    )
    .await?;
    let account_id = account(firm.id, &admin, "Conta baixa reabertura").await?;
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 10_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-10",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT active FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<bool>()
            .await?,
        Some(false)
    );
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    finance::undo_title_settlement(
        firm.id,
        settlement_id,
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-03-11",
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!("SELECT active FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    app.job(SweepCollectionReminders).await.assert_succeeded();
    assert_eq!(
        query!("SELECT count(*) FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}
