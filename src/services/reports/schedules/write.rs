use std::collections::HashSet;

use laravel::db;
use laravel::time::Timestamp;

use crate::models::FirmUser;
use crate::models::scheduled_report::{FREQUENCIES, FREQUENCY_MONTHLY, FREQUENCY_WEEKLY};
use crate::services::reports;
use laravel::validation::InvalidInput;

pub struct RawScheduleInput<'a> {
    pub name: &'a str,
    pub report_tab: &'a str,
    pub frequency: &'a str,
    pub day_of_week: Option<i16>,
    pub day_of_month: Option<i16>,
    pub period_months: i32,
    pub responsible_user_id: Option<i64>,
    pub recipient_user_ids: &'a [i64],
}

pub struct ValidatedSchedule {
    pub name: String,
    pub report_tab: String,
    pub frequency: String,
    pub day_of_week: Option<i16>,
    pub day_of_month: Option<i16>,
    pub period_months: i32,
    pub responsible_user_id: Option<i64>,
    pub recipient_user_ids: Vec<i64>,
}

pub async fn validate_schedule(firm_id: i64, input: RawScheduleInput<'_>) -> Result<ValidatedSchedule, InvalidInput> {
    let mut errors = InvalidInput::new();
    let name = input.name.trim().to_string();
    if name.is_empty() {
        errors.add("name", "Informe um nome para o agendamento.");
    }
    if !reports::TABS.contains(&input.report_tab) {
        errors.add("report_tab", "Selecione uma aba de relatório válida.");
    }
    let (day_of_week, day_of_month) = validate_cadence(&input, &mut errors);
    validate_responsible(firm_id, input.responsible_user_id, &mut errors).await;
    let recipient_user_ids = validate_recipients(firm_id, input.recipient_user_ids, &mut errors).await;

    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(ValidatedSchedule {
        name,
        report_tab: input.report_tab.to_string(),
        frequency: input.frequency.to_string(),
        day_of_week,
        day_of_month,
        period_months: input.period_months,
        responsible_user_id: input.responsible_user_id,
        recipient_user_ids,
    })
}

fn validate_cadence(input: &RawScheduleInput<'_>, errors: &mut InvalidInput) -> (Option<i16>, Option<i16>) {
    if !FREQUENCIES.contains(&input.frequency) {
        errors.add("frequency", "Selecione uma frequência válida.");
        return (None, None);
    }
    if input.frequency == FREQUENCY_WEEKLY {
        let valid = input.day_of_week.is_some_and(|d| (0..=6).contains(&d));
        if !valid {
            errors.add(
                "day_of_week",
                "Selecione um dia da semana entre 0 (domingo) e 6 (sábado).",
            );
        }
        return (input.day_of_week, None);
    }
    if input.frequency == FREQUENCY_MONTHLY {
        let valid = input.day_of_month.is_some_and(|d| (1..=28).contains(&d));
        if !valid {
            errors.add("day_of_month", "Selecione um dia do mês entre 1 e 28.");
        }
        return (None, input.day_of_month);
    }
    (None, None)
}

async fn validate_responsible(firm_id: i64, responsible_user_id: Option<i64>, errors: &mut InvalidInput) {
    let Some(uid) = responsible_user_id else {
        return;
    };
    let active = FirmUser::active_in_firm(uid, firm_id).await.ok().flatten().is_some();
    if !active {
        errors.add("responsible_user_id", "Selecione um responsável ativo do escritório.");
    }
}

async fn validate_recipients(firm_id: i64, raw_ids: &[i64], errors: &mut InvalidInput) -> Vec<i64> {
    let mut seen = HashSet::new();
    let unique: Vec<i64> = raw_ids.iter().copied().filter(|id| seen.insert(*id)).collect();
    if unique.is_empty() {
        errors.add(
            "recipient_user_ids",
            "Selecione ao menos um destinatário ativo do escritório.",
        );
        return unique;
    }
    for uid in &unique {
        let active = FirmUser::active_in_firm(*uid, firm_id).await.ok().flatten().is_some();
        if !active {
            errors.add(
                "recipient_user_ids",
                "Todos os destinatários devem ser membros ativos do escritório.",
            );
            break;
        }
    }
    unique
}

pub async fn insert_schedule(
    firm_id: i64,
    actor_id: i64,
    data: &ValidatedSchedule,
    next_run_at: Timestamp,
    now: Timestamp,
) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        let id = insert_schedule_row(tx, firm_id, actor_id, data, next_run_at, now).await?;
        insert_recipients(tx, firm_id, id, &data.recipient_user_ids, now).await?;
        Ok(id)
    })
    .await
}

async fn insert_schedule_row(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    actor_id: i64,
    data: &ValidatedSchedule,
    next_run_at: Timestamp,
    now: Timestamp,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO scheduled_reports (
            firm_id, created_by_user_id, name, report_tab, frequency, day_of_week, day_of_month,
            period_months, responsible_user_id, next_run_at, created_at, updated_at
         )
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11)
         RETURNING id",
    )
    .bind(firm_id)
    .bind(actor_id)
    .bind(&data.name)
    .bind(&data.report_tab)
    .bind(&data.frequency)
    .bind(data.day_of_week)
    .bind(data.day_of_month)
    .bind(data.period_months)
    .bind(data.responsible_user_id)
    .bind(next_run_at)
    .bind(now)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

pub async fn update_schedule(
    firm_id: i64,
    schedule_id: i64,
    data: &ValidatedSchedule,
    next_run_at: Timestamp,
    now: Timestamp,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let locked = tx
            .query("SELECT id FROM scheduled_reports WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(schedule_id)
            .scalar::<i64>()
            .await?;
        if locked.is_none() {
            return Err(laravel::abort(404));
        }
        update_schedule_row(tx, firm_id, schedule_id, data, next_run_at, now).await?;
        sync_recipients(tx, firm_id, schedule_id, &data.recipient_user_ids, now).await
    })
    .await
}

async fn update_schedule_row(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    schedule_id: i64,
    data: &ValidatedSchedule,
    next_run_at: Timestamp,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE scheduled_reports
         SET name = $1, report_tab = $2, frequency = $3, day_of_week = $4, day_of_month = $5,
             period_months = $6, responsible_user_id = $7, next_run_at = $8, updated_at = $9
         WHERE firm_id = $10 AND id = $11",
    )
    .bind(&data.name)
    .bind(&data.report_tab)
    .bind(&data.frequency)
    .bind(data.day_of_week)
    .bind(data.day_of_month)
    .bind(data.period_months)
    .bind(data.responsible_user_id)
    .bind(next_run_at)
    .bind(now)
    .bind(firm_id)
    .bind(schedule_id)
    .update()
    .await?;
    Ok(())
}

async fn sync_recipients(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    schedule_id: i64,
    recipient_ids: &[i64],
    now: Timestamp,
) -> laravel::Result<()> {
    let existing: Vec<i64> = tx
        .query("SELECT user_id FROM scheduled_report_recipients WHERE firm_id = $1 AND scheduled_report_id = $2")
        .bind(firm_id)
        .bind(schedule_id)
        .select_as::<i64>()
        .await?;

    let desired: HashSet<i64> = recipient_ids.iter().copied().collect();
    for uid in existing.into_iter().filter(|uid| !desired.contains(uid)) {
        tx.query(
            "DELETE FROM scheduled_report_recipients
             WHERE firm_id = $1 AND scheduled_report_id = $2 AND user_id = $3",
        )
        .bind(firm_id)
        .bind(schedule_id)
        .bind(uid)
        .delete()
        .await?;
    }

    insert_recipients(tx, firm_id, schedule_id, recipient_ids, now).await
}

async fn insert_recipients(
    tx: &mut db::Transaction<'_>,
    firm_id: i64,
    schedule_id: i64,
    recipient_ids: &[i64],
    now: Timestamp,
) -> laravel::Result<()> {
    for uid in recipient_ids {
        tx.query(
            "INSERT INTO scheduled_report_recipients (firm_id, scheduled_report_id, user_id, created_at)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (scheduled_report_id, user_id) DO NOTHING",
        )
        .bind(firm_id)
        .bind(schedule_id)
        .bind(*uid)
        .bind(now)
        .insert()
        .await?;
    }
    Ok(())
}
