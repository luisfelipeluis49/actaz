use laravel::crypt::{self};
use laravel::db::{self, Transaction};
use serde_json::json;

use super::*;

/// The form field with which a person says that money out on an income category is money given back.
pub const INCOME_REFUND_FIELD: &str = "income_refund";

/// Creates an append-only ledger row. Rule 8 separation and same-firm links are checked before commit.
pub async fn create_entry(firm_id: i64, input: NewEntry<'_>) -> laravel::Result<i64> {
    create_manual_entry(firm_id, input, ManualEntry::default()).await
}

/// What the person says about an entry of their own, besides the entry.
#[derive(Clone, Copy, Debug, Default)]
pub struct ManualEntry<'a> {
    /// Money out on an income category: it gives income back to who paid it.
    pub income_refund: bool,
    /// First day of the closed month that this entry of an open month corrects.
    pub corrects_month: Option<&'a str>,
}

/// [`create_entry`] with the answers of the person.
pub async fn create_manual_entry(firm_id: i64, input: NewEntry<'_>, answers: ManualEntry<'_>) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        ensure_manual_entry_allowed(tx, firm_id, input.category_id, (input.direction, answers.income_refund)).await?;
        ensure_open_tx(tx, firm_id, "occurred_on", input.occurred_on).await?;
        ensure_open_tx(tx, firm_id, "competence_month", input.competence_month).await?;
        if let Some(month) = answers.corrects_month
            && !is_closed_tx(tx, firm_id, month).await?
        {
            return Err(invalid_field(
                "corrects_month",
                "Escolha um mês fechado, ou deixe em branco.",
            ));
        }
        post_entry_tx(tx, firm_id, input, answers.corrects_month).await
    })
    .await
}

/// What a person may book by hand: no category that belongs to a linked flow, and no money out on an income category by
/// mistake, because it lowers the revenue and the estimated taxes. Reversals do not pass here.
pub(crate) async fn ensure_manual_entry_allowed(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    category_id: i64,
    (direction, income_refund): (&str, bool),
) -> laravel::Result<()> {
    let (code, nature) = tx
        .query("SELECT code,nature FROM finance_categories WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(category_id)
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if nature == "passivo_terceiros"
        || code == "valores_terceiros"
        || code == "honorarios_sucumbencia"
        || code == "passivo_fundos_clientes"
        || code.starts_with("sucumbencia_")
    {
        return Err(invalid_field(
            "category_id",
            "Esta categoria é reservada a fluxos financeiros vinculados e não pode ser lançada manualmente.",
        ));
    }
    if nature == "receita" && direction == "saida" && !income_refund {
        return Err(invalid_field(
            INCOME_REFUND_FIELD,
            "Uma saída em categoria de receita diminui a receita e os impostos estimados. Se for um gasto, escolha uma categoria de despesa. Se for devolução de receita, confirme.",
        ));
    }
    Ok(())
}

/// An entry that ActaZ makes from another record. The money moves on its own day, which must be open; when only the month
/// it belongs to is closed, it counts in the month of the payment and refers to the closed one.
pub(crate) async fn create_entry_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: NewEntry<'_>,
) -> laravel::Result<i64> {
    ensure_open_tx(tx, firm_id, "occurred_on", input.occurred_on).await?;
    let booking = booking_month_tx(tx, firm_id, input.competence_month, input.occurred_on).await?;
    let entry = NewEntry {
        competence_month: &booking.month,
        ..input
    };
    post_entry_tx(tx, firm_id, entry, booking.corrects.as_deref()).await
}

pub(crate) async fn post_entry_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: NewEntry<'_>,
    corrects_month: Option<&str>,
) -> laravel::Result<i64> {
    let encrypted = crypt::encrypt_string(input.description)?;
    ensure_entry_postable_tx(tx, firm_id, &input).await?;
    let id = insert_entry_row_tx(tx, firm_id, &input, (&encrypted, corrects_month)).await?;
    link_entry_tx(tx, firm_id, id, &input).await?;
    let event = AuditEvent {
        firm_id,
        user_id: input.audit_user_id,
        action: "finance.entry.created",
        subject_type: "FinanceEntry",
        subject_id: Some(id),
        subject_key: None,
        metadata: json!({"kind": input.direction}),
    };
    audit_tx(tx, event).await?;
    Ok(id)
}

async fn insert_entry_row_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewEntry<'_>,
    (encrypted, corrects_month): (&str, Option<&str>),
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
             occurred_on, competence_month, description, created_by, corrects_month)
             VALUES ($1, $2, $3, $4, $5, $6::date, $7::date, $8, $9, $10::date) RETURNING id",
    )
    .bind(firm_id)
    .bind(input.account_id)
    .bind(input.category_id)
    .bind(input.amount_cents)
    .bind(input.direction)
    .bind(input.occurred_on)
    .bind(input.competence_month)
    .bind(encrypted)
    .bind(input.created_by)
    .bind(corrects_month)
    .insert_returning_id()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

/// Links the entry to its contact and case when it has either.
async fn link_entry_tx(tx: &mut Transaction<'_>, firm_id: i64, id: i64, input: &NewEntry<'_>) -> laravel::Result<()> {
    if input.contact_id.is_some() || input.legal_case_id.is_some() {
        tx.query(
            "INSERT INTO finance_entry_links (firm_id, entry_id, contact_id, legal_case_id) VALUES ($1, $2, $3, $4)",
        )
        .bind(firm_id)
        .bind(id)
        .bind(input.contact_id)
        .bind(input.legal_case_id)
        .insert()
        .await?;
    }
    Ok(())
}

/// Locks the firm, category and account; both must be active, and only sole proprietors may post personal expenses.
async fn ensure_entry_postable_tx(tx: &mut Transaction<'_>, firm_id: i64, input: &NewEntry<'_>) -> laravel::Result<()> {
    let legal_form = tx
        .query("SELECT legal_form FROM firms WHERE id = $1 FOR SHARE")
        .bind(firm_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let category = tx
        .query("SELECT nature, active FROM finance_categories WHERE firm_id = $1 AND id = $2 FOR SHARE")
        .bind(firm_id)
        .bind(input.category_id)
        .select_one_as::<(String, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let account_active = tx
        .query("SELECT active FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
        .bind(firm_id)
        .bind(input.account_id)
        .scalar::<bool>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !category.1 || !account_active {
        return Err(invalid_field("account_id", "Selecione uma conta e categoria ativos."));
    }
    if legal_form != "autonomo_pf" && category.0 == "despesa_pessoal" {
        return Err(personal_expense_error());
    }
    Ok(())
}

/// Creates both sides of a transfer under one transaction and returns its stable group id.
pub async fn transfer(firm_id: i64, input: NewTransfer<'_>) -> laravel::Result<String> {
    if input.amount_cents <= 0 || input.from_account == input.to_account {
        return Err(invalid_field(
            "amount_brl",
            "Use contas diferentes e informe um valor positivo.",
        ));
    }
    let encrypted = crypt::encrypt_string(input.description)?;
    db::transaction(async |tx| {
        tx.query("SELECT legal_form FROM firms WHERE id = $1 FOR SHARE")
            .bind(firm_id)
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        ensure_open_tx(tx, firm_id, "occurred_on", input.occurred_on).await?;
        ensure_open_tx(tx, firm_id, "competence_month", input.competence_month).await?;
        let category_id = transfer_category_tx(tx, firm_id).await?;
        ensure_two_active_accounts_tx(tx, firm_id, &input).await?;
        let group_id = tx
            .query("SELECT gen_random_uuid()::text")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        insert_transfer_legs_tx(tx, firm_id, &input, category_id, (&encrypted, &group_id)).await?;
        let event = AuditEvent {
            firm_id,
            user_id: input.audit_user_id,
            action: "finance.transfer.created",
            subject_type: "FinanceTransfer",
            subject_id: None,
            subject_key: Some(&group_id),
            metadata: json!({"kind": "transferencia"}),
        };
        audit_tx(tx, event).await?;
        Ok(group_id)
    })
    .await
}

async fn transfer_category_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<i64> {
    tx.query("SELECT id FROM finance_categories WHERE firm_id = $1 AND code = 'transferencia_contas' AND nature = 'transferencia' AND active FOR SHARE")
        .bind(firm_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Both accounts are locked in id order and must be active.
async fn ensure_two_active_accounts_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewTransfer<'_>,
) -> laravel::Result<()> {
    let account_ids = if input.from_account < input.to_account {
        [input.from_account, input.to_account]
    } else {
        [input.to_account, input.from_account]
    };
    let mut active_count = 0;
    for account_id in account_ids {
        let active = tx
            .query("SELECT active FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
            .bind(firm_id)
            .bind(account_id)
            .scalar::<bool>()
            .await?;
        active_count += i64::from(active.unwrap_or(false));
    }
    if active_count != 2 {
        return Err(invalid_field("from_account_id", "Selecione duas contas ativas."));
    }
    Ok(())
}

/// The outflow from the source account and the inflow to the destination, sharing one group id.
async fn insert_transfer_legs_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewTransfer<'_>,
    category_id: i64,
    (encrypted, group_id): (&str, &str),
) -> laravel::Result<()> {
    for (account_id, direction) in [(input.from_account, "saida"), (input.to_account, "entrada")] {
        tx.query(
            "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
             occurred_on, competence_month, description, created_by, transfer_group_id)
             VALUES ($1, $2, $3, $4, $5, $6::date, $7::date, $8, $9, $10::uuid)",
        )
        .bind(firm_id)
        .bind(account_id)
        .bind(category_id)
        .bind(input.amount_cents)
        .bind(direction)
        .bind(input.occurred_on)
        .bind(input.competence_month)
        .bind(encrypted)
        .bind(input.created_by)
        .bind(group_id)
        .insert()
        .await?;
    }
    Ok(())
}
