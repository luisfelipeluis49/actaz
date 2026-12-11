use laravel::crypt::{self};
use laravel::db::{self, Transaction};
use laravel::time::ToSpan;
use laravel::validation::InvalidInput;
use serde_json::json;

use super::*;
use crate::support::civil_periods::add_months_cc132;

pub async fn create_titles(firm_id: i64, input: NewTitle<'_>) -> laravel::Result<Vec<i64>> {
    db::transaction(async |tx| create_titles_tx(tx, firm_id, input).await).await
}

pub(super) fn expected_title_nature(kind: &str, category_code: &str) -> Option<&'static str> {
    match (kind, category_code) {
        (_, "sucumbencia_devida_advogado" | "sucumbencia_pendente_rateio") => Some("passivo_terceiros"),
        ("pagar", _) => Some("despesa"),
        ("receber", _) => Some("receita"),
        _ => None,
    }
}

pub(crate) async fn create_titles_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: NewTitle<'_>,
) -> laravel::Result<Vec<i64>> {
    if input.installments == 0 || input.installments > 60 {
        let mut errors = InvalidInput::new();
        errors.add("installments", "Informe de 1 a 60 parcelas.");
        return Err(errors.into());
    }
    if input.amount_cents < i64::from(input.installments) {
        let mut errors = InvalidInput::new();
        errors.add(
            "installments",
            "O valor total deve permitir pelo menos R$ 0,01 em cada parcela.",
        );
        return Err(errors.into());
    }
    if input.description.trim().is_empty()
        || input.description.chars().count() > 140
        || input.amount_cents <= 0
        || input
            .document_number
            .is_some_and(|value| value.trim().is_empty() || value.chars().count() > 40)
    {
        let mut errors = InvalidInput::new();
        errors.add(
            "description",
            "Confira a descrição, o documento, o valor e o número de parcelas.",
        );
        return Err(errors.into());
    }
    let encrypted = crypt::encrypt_string(input.description)?;
    let due = input
        .due_on
        .parse::<laravel::time::civil::Date>()
        .map_err(|_| laravel::abort(422))?;
    let group_id = if input.installments > 1 {
        Some(
            tx.query("SELECT gen_random_uuid()::text")
                .scalar::<String>()
                .await?
                .ok_or_else(|| laravel::abort(500))?,
        )
    } else {
        None
    };
    tx.query("SELECT id FROM firms WHERE id = $1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let (nature, category_code) = tx
        .query("SELECT nature,code FROM finance_categories WHERE firm_id = $1 AND id = $2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(input.category_id)
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let expected = expected_title_nature(input.kind, &category_code);
    if expected.is_none_or(|expected| nature != expected) {
        let mut errors = InvalidInput::new();
        errors.add(
            "category_id",
            "Selecione uma categoria ativa e compatível com o título.",
        );
        return Err(errors.into());
    }
    if let Some(account_id) = input.default_account_id {
        let active = tx
            .query("SELECT active FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
            .bind(firm_id)
            .bind(account_id)
            .scalar::<bool>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if !active {
            let mut errors = InvalidInput::new();
            errors.add("default_account_id", "Selecione uma conta ativa.");
            return Err(errors.into());
        }
    }
    for contact_id in [input.contact_id].into_iter().flatten() {
        tx.query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(contact_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
    }
    for legal_case_id in [input.legal_case_id].into_iter().flatten() {
        tx.query("SELECT id FROM legal_cases WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(legal_case_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
    }
    let mut ids = Vec::with_capacity(usize::from(input.installments));
    let base = input.amount_cents / i64::from(input.installments);
    let remainder = input.amount_cents % i64::from(input.installments);
    let mut installment_due = due;
    for index in 0..input.installments {
        let amount = base + if index == 0 { remainder } else { 0 };
        let due_on = installment_due.to_string();
        installment_due = add_months_cc132(installment_due, 1);
        let id = tx
            .query(
                "INSERT INTO finance_titles (firm_id, kind, category_id, default_account_id, description,
             document_number, issued_on, due_on, competence_month, amount_cents, installment_group_id,
             installment_index, installment_total, created_by)
             VALUES ($1,$2,$3,$4,$5,$6,$7::date,$8::date,$9::date,$10,$11::uuid,$12,$13,$14) RETURNING id",
            )
            .bind(firm_id)
            .bind(input.kind)
            .bind(input.category_id)
            .bind(input.default_account_id)
            .bind(&encrypted)
            .bind(input.document_number)
            .bind(input.issued_on)
            .bind(&due_on)
            .bind(input.competence_month)
            .bind(amount)
            .bind(group_id.as_deref())
            .bind(if input.installments > 1 {
                Some(i16::from(index + 1))
            } else {
                None
            })
            .bind(if input.installments > 1 {
                Some(i16::from(input.installments))
            } else {
                None
            })
            .bind(input.created_by)
            .insert_returning_id()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        if input.contact_id.is_some() || input.legal_case_id.is_some() {
            tx.query(
                "INSERT INTO finance_title_links (firm_id,title_id,contact_id,legal_case_id) VALUES ($1,$2,$3,$4)",
            )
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
        audit_tx(
            tx,
            AuditEvent {
                firm_id,
                user_id: input.audit_user_id,
                action: "finance.title.created",
                subject_type: "FinanceTitle",
                subject_id: Some(id),
                subject_key: None,
                metadata: json!({"kind": input.kind}),
            },
        )
        .await?;
        ids.push(id);
    }
    Ok(ids)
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
    let Some((contact_type, email, phone, timezone)) = tx
        .query("SELECT contact_type,email,phone,timezone FROM contacts WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(contact_id)
        .select_one_as::<(String, Option<String>, Option<String>, String)>()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    let destinations = [("email", email.is_some()), ("whatsapp", phone.is_some())];
    for offset in crate::services::finance_collection::DEFAULT_REMINDER_OFFSETS {
        let reminder_date = crate::services::finance_collection::next_reminder_date(
            due_on
                .checked_add(i64::from(offset).days())
                .map_err(|_| laravel::abort(500))?,
        );
        for (channel, available) in destinations {
            if !available {
                continue;
            }
            let status = if contact_type == "client" {
                "agendada"
            } else {
                "sem_destinatario"
            };
            tx.query(
                "INSERT INTO collection_reminders(firm_id,title_id,offset_days,channel,timezone,scheduled_at,status)
                VALUES($1,$2,$3,$4,$5,(($6::date + time '09:00') AT TIME ZONE $5),$7)",
            )
            .bind(firm_id)
            .bind(title_id)
            .bind(offset)
            .bind(channel)
            .bind(&timezone)
            .bind(reminder_date.to_string())
            .bind(status)
            .insert()
            .await?;
        }
    }
    Ok(())
}

/// Creates one receivable through the finance-title rules inside a caller-owned transaction.
/// Invoice emission uses this so title creation, title audit, invoice linkage, and billing commit together.
pub async fn create_title_in_transaction(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: NewTitle<'_>,
) -> laravel::Result<i64> {
    if input.installments != 1
        || input.amount_cents <= 0
        || input.description.trim().is_empty()
        || input.description.chars().count() > 140
        || input
            .document_number
            .is_some_and(|value| value.trim().is_empty() || value.chars().count() > 40)
    {
        let mut errors = InvalidInput::new();
        errors.add(
            "description",
            "Confira a descrição, o documento, o valor e o número de parcelas.",
        );
        return Err(errors.into());
    }
    let due = input
        .due_on
        .parse::<laravel::time::civil::Date>()
        .map_err(|_| laravel::abort(422))?;
    let issued = input
        .issued_on
        .parse::<laravel::time::civil::Date>()
        .map_err(|_| laravel::abort(422))?;
    let competence = input
        .competence_month
        .parse::<laravel::time::civil::Date>()
        .map_err(|_| laravel::abort(422))?;
    if competence.day() != 1 {
        return Err(laravel::abort(422));
    }
    if !["pagar", "receber"].contains(&input.kind) {
        return Err(laravel::abort(422));
    }
    let encrypted = crypt::encrypt_string(input.description)?;
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let (nature, category_code) = tx
        .query("SELECT nature,code FROM finance_categories WHERE firm_id=$1 AND id=$2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(input.category_id)
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if expected_title_nature(input.kind, &category_code).is_none_or(|expected| nature != expected) {
        return Err(laravel::abort(422));
    }
    if let Some(account_id) = input.default_account_id {
        let active = tx
            .query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
            .bind(firm_id)
            .bind(account_id)
            .scalar::<bool>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if !active {
            return Err(laravel::abort(422));
        }
    }
    for contact_id in [input.contact_id].into_iter().flatten() {
        if !tx
            .query("SELECT id FROM contacts WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(contact_id)
            .select_as::<(i64,)>()
            .await?
            .iter()
            .any(|_| true)
        {
            return Err(laravel::abort(404));
        }
    }
    for case_id in [input.legal_case_id].into_iter().flatten() {
        if !tx
            .query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(case_id)
            .select_as::<(i64,)>()
            .await?
            .iter()
            .any(|_| true)
        {
            return Err(laravel::abort(404));
        }
    }
    let id = tx.query("INSERT INTO finance_titles(firm_id,kind,category_id,default_account_id,description,document_number,issued_on,due_on,competence_month,amount_cents,created_by)
        VALUES($1,$2,$3,$4,$5,$6,$7::date,$8::date,$9::date,$10,$11) RETURNING id")
        .bind(firm_id).bind(input.kind).bind(input.category_id).bind(input.default_account_id).bind(encrypted)
        .bind(input.document_number).bind(issued.to_string()).bind(due.to_string()).bind(competence.to_string())
        .bind(input.amount_cents).bind(input.created_by).scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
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
    audit_tx(
        tx,
        AuditEvent {
            firm_id,
            user_id: input.audit_user_id,
            action: "finance.title.created",
            subject_type: "FinanceTitle",
            subject_id: Some(id),
            subject_key: None,
            metadata: json!({"kind": input.kind}),
        },
    )
    .await?;
    Ok(id)
}
