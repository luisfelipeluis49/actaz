use laravel::crypt::{self};
use laravel::db::{self, Transaction};
use laravel::time::ToSpan;
use serde_json::json;

use super::*;
use crate::support::civil_periods::add_months_cc132;

pub async fn create_titles(firm_id: i64, input: NewTitle<'_>) -> laravel::Result<Vec<i64>> {
    db::transaction(async |tx| {
        // The strong lock first: two people who already hold the weak one of the check would wait for each other.
        lock_firm_update_tx(tx, firm_id).await?;
        // Clients' money is in no month of the books.
        let (nature, _) = category_nature_tx(tx, firm_id, input.category_id).await?;
        if nature != "passivo_terceiros" {
            ensure_open_tx(tx, firm_id, "competence_month", input.competence_month).await?;
        }
        create_titles_tx(tx, firm_id, input).await
    })
    .await
}

pub(super) fn expected_title_nature(kind: &str, category_code: &str) -> Option<&'static str> {
    match (kind, category_code) {
        (_, "sucumbencia_devida_advogado" | "sucumbencia_pendente_rateio") => Some("passivo_terceiros"),
        ("pagar", _) => Some("despesa"),
        ("receber", _) => Some("receita"),
        _ => None,
    }
}

/// Titles that ActaZ makes from another record belong to the current month when their own is closed.
pub(crate) async fn create_titles_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: NewTitle<'_>,
) -> laravel::Result<Vec<i64>> {
    validate_installment_input(&input)?;
    let encrypted = crypt::encrypt_string(input.description)?;
    let due = input
        .due_on
        .parse::<laravel::time::civil::Date>()
        .map_err(|_| laravel::abort(422))?;
    let group_id = new_installment_group_tx(tx, input.installments).await?;
    lock_firm_update_tx(tx, firm_id).await?;
    ensure_installment_refs_tx(tx, firm_id, &input).await?;
    let booking = title_booking_tx(tx, firm_id, &input).await?;
    let mut ids = Vec::with_capacity(usize::from(input.installments));
    let base = input.amount_cents / i64::from(input.installments);
    let remainder = input.amount_cents % i64::from(input.installments);
    let mut installment_due = due;
    for index in 0..input.installments {
        let amount = base + if index == 0 { remainder } else { 0 };
        let due_on = installment_due.to_string();
        installment_due = add_months_cc132(installment_due, 1);
        let installment = Installment {
            index,
            amount,
            due_on: &due_on,
            booking: &booking,
        };
        let id = insert_installment_tx(tx, firm_id, &input, (&encrypted, group_id.as_deref()), installment).await?;
        finish_new_title_tx(tx, firm_id, id, &input, due).await?;
        ids.push(id);
    }
    Ok(ids)
}

struct Installment<'a> {
    index: u8,
    amount: i64,
    due_on: &'a str,
    booking: &'a Booking,
}

/// Clients' money is in no month of the books: its titles keep the month they have.
async fn title_booking_tx(tx: &mut Transaction<'_>, firm_id: i64, input: &NewTitle<'_>) -> laravel::Result<Booking> {
    let (nature, _) = category_nature_tx(tx, firm_id, input.category_id).await?;
    if nature == "passivo_terceiros" {
        return Ok(Booking {
            month: input.competence_month.to_owned(),
            corrects: None,
        });
    }
    booking_month_tx(tx, firm_id, input.competence_month, &today()?.to_string()).await
}

fn validate_installment_input(input: &NewTitle<'_>) -> laravel::Result<()> {
    if input.installments == 0 || input.installments > 60 {
        return Err(invalid_field("installments", "Informe de 1 a 60 parcelas."));
    }
    if input.amount_cents < i64::from(input.installments) {
        return Err(invalid_field(
            "installments",
            "O valor total deve permitir pelo menos R$ 0,01 em cada parcela.",
        ));
    }
    if invalid_description_or_document(input) || input.amount_cents <= 0 {
        return Err(invalid_field(
            "description",
            "Confira a descrição, o documento, o valor e o número de parcelas.",
        ));
    }
    Ok(())
}

fn invalid_description_or_document(input: &NewTitle<'_>) -> bool {
    input.description.trim().is_empty()
        || input.description.chars().count() > 140
        || input
            .document_number
            .is_some_and(|value| value.trim().is_empty() || value.chars().count() > 40)
}

/// Installments share one group id.
async fn new_installment_group_tx(tx: &mut Transaction<'_>, installments: u8) -> laravel::Result<Option<String>> {
    if installments <= 1 {
        return Ok(None);
    }
    let group = tx.query("SELECT gen_random_uuid()::text").scalar::<String>().await?;
    Ok(Some(group.ok_or_else(|| laravel::abort(500))?))
}

/// The category must be active and fit the title kind; account, contact and case must exist in the firm.
async fn ensure_installment_refs_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewTitle<'_>,
) -> laravel::Result<()> {
    let (nature, category_code) = category_nature_tx(tx, firm_id, input.category_id).await?;
    if expected_title_nature(input.kind, &category_code).is_none_or(|expected| nature != expected) {
        return Err(invalid_field(
            "category_id",
            "Selecione uma categoria ativa e compatível com o título.",
        ));
    }
    if let Some(account_id) = input.default_account_id
        && !account_active_tx(tx, firm_id, account_id).await?
    {
        return Err(invalid_field("default_account_id", "Selecione uma conta ativa."));
    }
    if let Some(contact_id) = input.contact_id {
        ensure_contact_exists_tx(tx, firm_id, contact_id).await?;
    }
    if let Some(legal_case_id) = input.legal_case_id {
        ensure_case_exists_tx(tx, firm_id, legal_case_id).await?;
    }
    Ok(())
}

async fn category_nature_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    category_id: i64,
) -> laravel::Result<(String, String)> {
    tx.query("SELECT nature,code FROM finance_categories WHERE firm_id = $1 AND id = $2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(category_id)
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn account_active_tx(tx: &mut Transaction<'_>, firm_id: i64, account_id: i64) -> laravel::Result<bool> {
    tx.query("SELECT active FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
        .bind(firm_id)
        .bind(account_id)
        .scalar::<bool>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn ensure_contact_exists_tx(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2")
        .bind(firm_id)
        .bind(contact_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

async fn ensure_case_exists_tx(tx: &mut Transaction<'_>, firm_id: i64, legal_case_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM legal_cases WHERE firm_id = $1 AND id = $2")
        .bind(firm_id)
        .bind(legal_case_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

async fn insert_installment_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewTitle<'_>,
    (encrypted, group_id): (&str, Option<&str>),
    installment: Installment<'_>,
) -> laravel::Result<i64> {
    let installments = input.installments;
    let numbered = |value: u8| (installments > 1).then(|| i16::from(value));
    tx.query(
        "INSERT INTO finance_titles (firm_id, kind, category_id, default_account_id, description,
         document_number, issued_on, due_on, competence_month, amount_cents, installment_group_id,
         installment_index, installment_total, created_by, corrects_month)
         VALUES ($1,$2,$3,$4,$5,$6,$7::date,$8::date,$9::date,$10,$11::uuid,$12,$13,$14,$15::date) RETURNING id",
    )
    .bind(firm_id)
    .bind(input.kind)
    .bind(input.category_id)
    .bind(input.default_account_id)
    .bind(encrypted)
    .bind(input.document_number)
    .bind(input.issued_on)
    .bind(installment.due_on)
    .bind(&installment.booking.month)
    .bind(installment.amount)
    .bind(group_id)
    .bind(numbered(installment.index + 1))
    .bind(numbered(installments))
    .bind(input.created_by)
    .bind(installment.booking.corrects.as_deref())
    .insert_returning_id()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

/// Links the new title to its contact and case, starts collection for receivables and audits the creation.
async fn finish_new_title_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    id: i64,
    input: &NewTitle<'_>,
    due: laravel::time::civil::Date,
) -> laravel::Result<()> {
    if input.contact_id.is_some() || input.legal_case_id.is_some() {
        tx.query("INSERT INTO finance_title_links(firm_id,title_id,contact_id,legal_case_id) VALUES($1,$2,$3,$4)")
            .bind(firm_id)
            .bind(id)
            .bind(input.contact_id)
            .bind(input.legal_case_id)
            .insert()
            .await?;
    }
    if input.kind == "receber" {
        initialize_receivable_collection(tx, firm_id, id, due, input.contact_id).await?;
    }
    let event = AuditEvent {
        firm_id,
        user_id: input.audit_user_id,
        action: "finance.title.created",
        subject_type: "FinanceTitle",
        subject_id: Some(id),
        subject_key: None,
        metadata: json!({"kind": input.kind}),
    };
    audit_tx(tx, event).await
}

async fn initialize_receivable_collection(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    due_on: laravel::time::civil::Date,
    contact_id: Option<i64>,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO finance_title_charges(firm_id,title_id) VALUES($1,$2) ON CONFLICT (firm_id,title_id) DO NOTHING",
    )
    .bind(firm_id)
    .bind(title_id)
    .insert()
    .await?;

    let Some(contact_id) = contact_id else {
        return Ok(());
    };
    insert_default_reminders_tx(tx, firm_id, title_id, due_on, contact_id).await
}

async fn insert_default_reminders_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    due_on: laravel::time::civil::Date,
    contact_id: i64,
) -> laravel::Result<()> {
    let (status, channels, timezone) = reminder_destinations_tx(tx, firm_id, contact_id).await?;
    for offset in crate::services::finance_collection::DEFAULT_REMINDER_OFFSETS {
        let reminder_date = crate::services::finance_collection::next_reminder_date(
            due_on
                .checked_add(i64::from(offset).days())
                .map_err(|_| laravel::abort(500))?,
        );
        for channel in &channels {
            if *channel == "whatsapp" && offset > 0 {
                continue;
            }
            let reminder = Reminder {
                offset,
                channel,
                timezone: &timezone,
                date: reminder_date,
                status,
            };
            insert_reminder_tx(tx, firm_id, title_id, &reminder).await?;
        }
    }
    Ok(())
}

/// The reminder status, the channels the contact can be reached on, and the contact's timezone.
async fn reminder_destinations_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<(&'static str, Vec<&'static str>, String)> {
    let Some((contact_type, email, phone, timezone)) = tx
        .query("SELECT contact_type,email,phone,timezone FROM contacts WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(contact_id)
        .select_one_as::<(String, Option<String>, Option<String>, String)>()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    let status = if contact_type == "client" {
        "agendada"
    } else {
        "sem_destinatario"
    };
    let channels = [("email", email.is_some()), ("whatsapp", phone.is_some())]
        .into_iter()
        .filter_map(|(channel, available)| available.then_some(channel))
        .collect();
    Ok((status, channels, timezone))
}

struct Reminder<'a> {
    offset: i16,
    channel: &'a str,
    timezone: &'a str,
    date: laravel::time::civil::Date,
    status: &'a str,
}

async fn insert_reminder_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    reminder: &Reminder<'_>,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO collection_reminders(firm_id,title_id,offset_days,channel,timezone,scheduled_at,status)
        VALUES($1,$2,$3,$4,$5,(($6::date + time '09:00') AT TIME ZONE $5),$7)",
    )
    .bind(firm_id)
    .bind(title_id)
    .bind(reminder.offset)
    .bind(reminder.channel)
    .bind(reminder.timezone)
    .bind(reminder.date.to_string())
    .bind(reminder.status)
    .insert()
    .await?;
    Ok(())
}

/// Creates one receivable through the finance-title rules inside a caller-owned transaction.
/// Invoice emission uses this so title creation, title audit, invoice linkage, and billing commit together.
pub async fn create_title_in_transaction(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: NewTitle<'_>,
) -> laravel::Result<i64> {
    if input.installments != 1 || input.amount_cents <= 0 || invalid_description_or_document(&input) {
        return Err(invalid_field(
            "description",
            "Confira a descrição, o documento, o valor e o número de parcelas.",
        ));
    }
    let [due, issued, competence] = [input.due_on, input.issued_on, input.competence_month].map(parse_date_or_422);
    let (due, issued, competence) = (due?, issued?, competence?);
    if competence.day() != 1 || !["pagar", "receber"].contains(&input.kind) {
        return Err(laravel::abort(422));
    }
    let encrypted = crypt::encrypt_string(input.description)?;
    lock_firm_update_tx(tx, firm_id).await?;
    ensure_single_title_refs_tx(tx, firm_id, &input).await?;
    let booking = title_booking_tx(tx, firm_id, &input).await?;
    let id = tx.query("INSERT INTO finance_titles(firm_id,kind,category_id,default_account_id,description,document_number,issued_on,due_on,competence_month,amount_cents,created_by,corrects_month)
        VALUES($1,$2,$3,$4,$5,$6,$7::date,$8::date,$9::date,$10,$11,$12::date) RETURNING id")
        .bind(firm_id).bind(input.kind).bind(input.category_id).bind(input.default_account_id).bind(encrypted)
        .bind(input.document_number).bind(issued.to_string()).bind(due.to_string()).bind(booking.month)
        .bind(input.amount_cents).bind(input.created_by).bind(booking.corrects).scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
    finish_new_title_tx(tx, firm_id, id, &input, due).await?;
    Ok(id)
}

fn parse_date_or_422(value: &str) -> laravel::Result<laravel::time::civil::Date> {
    value
        .parse::<laravel::time::civil::Date>()
        .map_err(|_| laravel::abort(422))
}

/// Like the installment checks, but failures abort with 422 (the caller already validated the form).
async fn ensure_single_title_refs_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewTitle<'_>,
) -> laravel::Result<()> {
    let (nature, category_code) = category_nature_tx(tx, firm_id, input.category_id).await?;
    if expected_title_nature(input.kind, &category_code).is_none_or(|expected| nature != expected) {
        return Err(laravel::abort(422));
    }
    if let Some(account_id) = input.default_account_id
        && !account_active_tx(tx, firm_id, account_id).await?
    {
        return Err(laravel::abort(422));
    }
    if let Some(contact_id) = input.contact_id {
        ensure_contact_exists_tx(tx, firm_id, contact_id).await?;
    }
    if let Some(legal_case_id) = input.legal_case_id {
        ensure_case_exists_tx(tx, firm_id, legal_case_id).await?;
    }
    Ok(())
}
