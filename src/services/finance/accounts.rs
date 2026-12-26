use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use laravel::validation::InvalidInput;
use serde_json::json;

use super::*;
use crate::support::lenient_encrypted::{LenientEncrypted, shown};

const ENTRIES: &str = "finance_entries";

#[derive(FromRow)]
struct StoredEntry {
    id: i64,
    account_id: i64,
    account_name: String,
    category_id: i64,
    category_name: String,
    nature: String,
    amount_cents: i64,
    direction: String,
    occurred_on: String,
    competence_month: String,
    description: LenientEncrypted<String>,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
    reverses_entry_id: Option<i64>,
    reversal_reason: LenientEncrypted<String>,
    active_title_settlement_id: Option<i64>,
    corrects_month: Option<String>,
    transfer_group_id: Option<String>,
}

/// The accounts with what they hold at the end of today: an entry dated later is not in the balance yet.
pub async fn accounts(firm_id: i64) -> laravel::Result<Vec<Account>> {
    let today = today()?;
    db::query!(
        "SELECT a.id, a.kind, a.name, a.bank_code, a.branch, a.account_number_last4,
        a.account_number_encrypted IS NOT NULL AS account_number_present,
        a.active, a.shown_on_invoices, a.opening_balance_cents::text AS opening_balance_cents,
        a.opened_on::text AS opened_on,
        (a.opening_balance_cents + COALESCE((
            SELECT sum(CASE e.direction WHEN 'entrada' THEN e.amount_cents ELSE -e.amount_cents END)
            FROM finance_entries e
            WHERE e.firm_id = a.firm_id AND e.account_id = a.id AND e.occurred_on <= {today}::date
        ), 0))::text AS balance_cents
        FROM finance_accounts a
        WHERE a.firm_id = {firm_id} ORDER BY a.active DESC, a.name, a.id"
    )
    .select_as::<Account>()
    .await
}

pub async fn categories(firm_id: i64) -> laravel::Result<Vec<Category>> {
    db::query!(
        "SELECT id, code, name, nature, active FROM finance_categories
        WHERE firm_id = {firm_id} ORDER BY active DESC, nature, name, id"
    )
    .select_as::<Category>()
    .await
}

pub async fn entries(firm_id: i64) -> laravel::Result<Vec<Entry>> {
    let rows = db::query!(
        "SELECT e.id, e.account_id, a.name AS account_name, e.category_id, c.name AS category_name,
        c.nature, e.amount_cents, e.direction, e.occurred_on::text AS occurred_on,
        e.competence_month::text AS competence_month, e.description,
        l.contact_id, l.legal_case_id, e.reverses_entry_id, e.reversal_reason_encrypted AS reversal_reason,
        ts.id AS active_title_settlement_id, e.corrects_month::text AS corrects_month, e.transfer_group_id::text AS transfer_group_id
        FROM finance_entries e JOIN finance_accounts a ON a.firm_id = e.firm_id AND a.id = e.account_id
        JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
        LEFT JOIN finance_entry_links l ON l.firm_id = e.firm_id AND l.entry_id = e.id
        LEFT JOIN finance_title_settlements ts ON ts.firm_id = e.firm_id AND ts.entry_id = e.id
            AND ts.reversed_by_entry_id IS NULL
        WHERE e.firm_id = {firm_id} ORDER BY e.occurred_on DESC, e.id DESC LIMIT 500"
    )
    .select_as::<StoredEntry>()
    .await?;
    Ok(rows.into_iter().map(to_entry).collect())
}

/// Converts a stored entry to its response shape; the description and reversal reason are decrypted.
fn to_entry(row: StoredEntry) -> Entry {
    Entry {
        id: row.id,
        account_id: row.account_id,
        account_name: row.account_name,
        category_id: row.category_id,
        category_name: row.category_name,
        nature: row.nature,
        amount_cents: row.amount_cents.to_string(),
        direction: row.direction,
        occurred_on: row.occurred_on,
        competence_month: row.competence_month,
        description: shown(&row.description, ENTRIES, row.id),
        contact_id: row.contact_id,
        legal_case_id: row.legal_case_id,
        case_reference: None,
        reverses_entry_id: row.reverses_entry_id,
        reversal_reason: row.reversal_reason.shown(ENTRIES, row.id),
        active_title_settlement_id: row.active_title_settlement_id,
        corrects_month: row.corrects_month,
        transfer_group_id: row.transfer_group_id,
    }
}

/// Locks the firm row, so concurrent finance changes of the firm wait for this transaction.
async fn lock_firm_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id = $1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

pub async fn create_account(firm_id: i64, input: NewAccount<'_>) -> laravel::Result<i64> {
    let encrypted = input.account_number.map(crypt::encrypt_string).transpose()?;
    let last4 = account_last4(input.account_number);
    db::transaction(async |tx| create_account_tx(tx, firm_id, &input, encrypted, last4).await).await
}

/// An account number as the bank writes it: digits, and at the end a check digit that can be an X, with or without a
/// hyphen before it. `None` when it is anything else.
pub fn parse_account_number(typed: &str) -> Option<String> {
    let number = typed.trim().to_ascii_uppercase();
    let (main, check) = match number.split_once('-') {
        Some((main, check)) => (main, check),
        None => (number.strip_suffix('X').unwrap_or(&number), "0"),
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let check = check == "X" || (digits(check) && check.len() <= 2);
    (digits(main) && check && number.len() <= 80).then_some(number)
}

/// The last four digits of an account number, when it has at least six. Bank files are compared with them, so an X does
/// not count.
pub(super) fn account_last4(number: Option<&str>) -> Option<String> {
    let digits: String = number?.chars().filter(char::is_ascii_digit).collect();
    (digits.len() >= 6).then(|| digits[digits.len() - 4..].to_owned())
}

async fn insert_account_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewAccount<'_>,
    encrypted: Option<String>,
    last4: Option<String>,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO finance_accounts (firm_id, kind, name, bank_code, branch,
                account_number_encrypted, account_number_last4, opening_balance_cents, opened_on)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::date) RETURNING id",
    )
    .bind(firm_id)
    .bind(input.kind)
    .bind(input.name)
    .bind(input.bank_code)
    .bind(input.branch)
    .bind(encrypted)
    .bind(last4)
    .bind(input.opening_balance_cents)
    .bind(input.opened_on)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

async fn create_account_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewAccount<'_>,
    encrypted: Option<String>,
    last4: Option<String>,
) -> laravel::Result<i64> {
    lock_firm_tx(tx, firm_id).await?;
    if input.opening_balance_cents != 0 {
        ensure_open_tx(tx, firm_id, "opened_on", input.opened_on).await?;
    }
    let id = insert_account_tx(tx, firm_id, input, encrypted, last4).await?;
    audit_tx(
        tx,
        AuditEvent {
            firm_id,
            user_id: input.audit_user_id,
            action: "finance.account.created",
            subject_type: "FinanceAccount",
            subject_id: Some(id),
            subject_key: None,
            metadata: json!({"kind": input.kind}),
        },
    )
    .await?;
    Ok(id)
}

pub async fn deactivate_account(firm_id: i64, id: i64, audit_user_id: i64) -> laravel::Result<()> {
    set_account_active(firm_id, id, false, audit_user_id).await
}

pub async fn reactivate_account(firm_id: i64, id: i64, audit_user_id: i64) -> laravel::Result<()> {
    set_account_active(firm_id, id, true, audit_user_id).await
}

async fn set_account_active(firm_id: i64, id: i64, active: bool, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm_tx(tx, firm_id).await?;
        tx.query("SELECT id FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query(
            "UPDATE finance_accounts SET active = $1, shown_on_invoices = shown_on_invoices AND $1, updated_at = now()
             WHERE firm_id = $2 AND id = $3",
        )
        .bind(active)
        .bind(firm_id)
        .bind(id)
        .update()
        .await?;
        audit_tx(
            tx,
            AuditEvent {
                firm_id,
                user_id: audit_user_id,
                action: if active {
                    "finance.account.reactivated"
                } else {
                    "finance.account.deactivated"
                },
                subject_type: "FinanceAccount",
                subject_id: Some(id),
                subject_key: None,
                metadata: json!({}),
            },
        )
        .await?;
        Ok(())
    })
    .await
}

pub async fn create_category(
    firm_id: i64,
    code: &str,
    name: &str,
    nature: &str,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        lock_firm_tx(tx, firm_id).await?;
        let id = tx
            .query("INSERT INTO finance_categories (firm_id, code, name, nature) VALUES ($1, $2, $3, $4) RETURNING id")
            .bind(firm_id)
            .bind(code)
            .bind(name)
            .bind(nature)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        audit_tx(
            tx,
            AuditEvent {
                firm_id,
                user_id: audit_user_id,
                action: "finance.category.created",
                subject_type: "FinanceCategory",
                subject_id: Some(id),
                subject_key: None,
                metadata: json!({"nature": nature}),
            },
        )
        .await?;
        Ok(id)
    })
    .await
}

pub async fn update_category(
    firm_id: i64,
    id: i64,
    name: &str,
    active: bool,
    nature: &str,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        update_category_tx(tx, firm_id, id, name, active, nature).await?;
        audit_tx(
            tx,
            AuditEvent {
                firm_id,
                user_id: audit_user_id,
                action: "finance.category.updated",
                subject_type: "FinanceCategory",
                subject_id: Some(id),
                subject_key: None,
                metadata: json!({}),
            },
        )
        .await?;
        Ok(())
    })
    .await
}

/// Renames or reactivates a category. Its nature can only change while it has no entries.
async fn update_category_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    id: i64,
    name: &str,
    active: bool,
    nature: &str,
) -> laravel::Result<()> {
    lock_firm_tx(tx, firm_id).await?;
    let current = tx
        .query("SELECT nature FROM finance_categories WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if current == nature {
        tx.query("UPDATE finance_categories SET name = $1, active = $2 WHERE firm_id = $3 AND id = $4")
            .bind(name)
            .bind(active)
            .bind(firm_id)
            .bind(id)
            .update()
            .await?;
        return Ok(());
    }
    ensure_nature_can_change_tx(tx, firm_id, id).await?;
    tx.query("UPDATE finance_categories SET name = $1, active = $2, nature = $3 WHERE firm_id = $4 AND id = $5")
        .bind(name)
        .bind(active)
        .bind(nature)
        .bind(firm_id)
        .bind(id)
        .update()
        .await?;
    Ok(())
}

/// Fails once the category has entries: its nature is then fixed.
async fn ensure_nature_can_change_tx(tx: &mut Transaction<'_>, firm_id: i64, category_id: i64) -> laravel::Result<()> {
    let has_entries = tx
        .query("SELECT EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = $1 AND category_id = $2)")
        .bind(firm_id)
        .bind(category_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !has_entries {
        return Ok(());
    }
    let mut errors = InvalidInput::new();
    errors.add(
        "nature",
        "A natureza não pode ser alterada após o primeiro lançamento nesta categoria.",
    );
    Err(errors.into())
}

pub async fn update_fiscal_profile(
    firm_id: i64,
    legal_form: &str,
    tax_regime: &str,
    revenue_recognition: &str,
    explicit_recognition_override: bool,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm_tx(tx, firm_id).await?;
        write_fiscal_profile_tx(
            tx,
            firm_id,
            legal_form,
            tax_regime,
            revenue_recognition,
            explicit_recognition_override,
        )
        .await?;
        audit_tx(
            tx,
            AuditEvent {
                firm_id,
                user_id: audit_user_id,
                action: "finance.fiscal_profile.updated",
                subject_type: "Firm",
                subject_id: Some(firm_id),
                subject_key: None,
                metadata: json!({"kind": tax_regime}),
            },
        )
        .await?;
        Ok(())
    })
    .await
}

/// Stores the firm's fiscal profile; the recognition override is only switched on when explicitly requested.
async fn write_fiscal_profile_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    legal_form: &str,
    tax_regime: &str,
    revenue_recognition: &str,
    explicit_recognition_override: bool,
) -> laravel::Result<()> {
    if explicit_recognition_override {
        tx.query("SET LOCAL actaz.finance_recognition_override = 'on'")
            .statement()
            .await?;
    }
    tx.query(
        "UPDATE firms SET legal_form = $1, tax_regime = $2, revenue_recognition = $3, updated_at = now()
             WHERE id = $4",
    )
    .bind(legal_form)
    .bind(tax_regime)
    .bind(revenue_recognition)
    .bind(firm_id)
    .update()
    .await?;
    Ok(())
}
