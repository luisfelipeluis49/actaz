//! Finance operations for rules 8, 20 (data model), 21 and 22.
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::time::ToSpan;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::{Value, json};

use crate::support::civil_periods::add_months_cc132;

#[derive(Debug, Serialize, FromRow)]
pub struct Account {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub bank_code: Option<String>,
    pub branch: Option<String>,
    pub account_number_last4: Option<String>,
    pub account_number_present: bool,
    pub active: bool,
    pub opening_balance_cents: String,
    pub opened_on: String,
    pub balance_cents: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct Category {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub nature: String,
    pub active: bool,
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub id: i64,
    pub account_id: i64,
    pub account_name: String,
    pub category_id: i64,
    pub category_name: String,
    pub nature: String,
    pub amount_cents: String,
    pub direction: String,
    pub occurred_on: String,
    pub competence_month: String,
    pub description: String,
    #[serde(skip)]
    pub contact_id: Option<i64>,
    #[serde(skip)]
    pub legal_case_id: Option<i64>,
    pub case_reference: Option<String>,
    pub reverses_entry_id: Option<i64>,
    pub reversal_reason: Option<String>,
    pub active_title_settlement_id: Option<i64>,
    pub transfer_group_id: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct BookRow {
    pub category_code: String,
    pub category_name: String,
    pub direction: String,
    pub total_cents: String,
}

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
    description: Encrypted<String>,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
    reverses_entry_id: Option<i64>,
    reversal_reason: Option<Encrypted<String>>,
    active_title_settlement_id: Option<i64>,
    transfer_group_id: Option<String>,
}

pub struct NewAccount<'a> {
    pub kind: &'a str,
    pub name: &'a str,
    pub bank_code: Option<&'a str>,
    pub branch: Option<&'a str>,
    pub account_number: Option<&'a str>,
    pub opening_balance_cents: i64,
    pub opened_on: &'a str,
    pub audit_user_id: i64,
}

pub struct NewEntry<'a> {
    pub account_id: i64,
    pub category_id: i64,
    pub amount_cents: i64,
    pub direction: &'a str,
    pub occurred_on: &'a str,
    pub competence_month: &'a str,
    pub description: &'a str,
    pub contact_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub created_by: i64,
    pub audit_user_id: i64,
}

pub struct NewTransfer<'a> {
    pub from_account: i64,
    pub to_account: i64,
    pub amount_cents: i64,
    pub occurred_on: &'a str,
    pub competence_month: &'a str,
    pub description: &'a str,
    pub created_by: i64,
    pub audit_user_id: i64,
}

pub async fn accounts(firm_id: i64) -> laravel::Result<Vec<Account>> {
    db::query!(
        "SELECT a.id, a.kind, a.name, a.bank_code, a.branch, a.account_number_last4,
        a.account_number_encrypted IS NOT NULL AS account_number_present,
        a.active, a.opening_balance_cents::text AS opening_balance_cents,
        a.opened_on::text AS opened_on, b.balance_cents::text AS balance_cents
        FROM finance_accounts a JOIN finance_account_balances b ON b.firm_id = a.firm_id AND b.account_id = a.id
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
        ts.id AS active_title_settlement_id, e.transfer_group_id::text AS transfer_group_id
        FROM finance_entries e JOIN finance_accounts a ON a.firm_id = e.firm_id AND a.id = e.account_id
        JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
        LEFT JOIN finance_entry_links l ON l.firm_id = e.firm_id AND l.entry_id = e.id
        LEFT JOIN finance_title_settlements ts ON ts.firm_id = e.firm_id AND ts.entry_id = e.id
            AND ts.reversed_by_entry_id IS NULL
        WHERE e.firm_id = {firm_id} ORDER BY e.occurred_on DESC, e.id DESC LIMIT 500"
    )
    .select_as::<StoredEntry>()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(Entry {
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
                description: row.description.as_str().to_owned(),
                contact_id: row.contact_id,
                legal_case_id: row.legal_case_id,
                case_reference: None,
                reverses_entry_id: row.reverses_entry_id,
                reversal_reason: row.reversal_reason.map(|value| value.as_str().to_owned()),
                active_title_settlement_id: row.active_title_settlement_id,
                transfer_group_id: row.transfer_group_id,
            })
        })
        .collect()
}

pub async fn create_account(firm_id: i64, input: NewAccount<'_>) -> laravel::Result<i64> {
    let NewAccount {
        kind,
        name,
        bank_code,
        branch,
        account_number,
        opening_balance_cents,
        opened_on,
        audit_user_id,
    } = input;
    let encrypted = account_number.map(crypt::encrypt_string).transpose()?;
    let last4: Option<String> = account_number.and_then(|number| {
        (number.len() >= 6).then(|| {
            number
                .chars()
                .rev()
                .take(4)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        })
    });
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id = $1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        let id = tx
            .query(
                "INSERT INTO finance_accounts (firm_id, kind, name, bank_code, branch,
                account_number_encrypted, account_number_last4, opening_balance_cents, opened_on)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::date) RETURNING id",
            )
            .bind(firm_id)
            .bind(kind)
            .bind(name)
            .bind(bank_code)
            .bind(branch)
            .bind(encrypted)
            .bind(last4)
            .bind(opening_balance_cents)
            .bind(opened_on)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        audit_tx(
            tx,
            AuditEvent {
                firm_id,
                user_id: audit_user_id,
                action: "finance.account.created",
                subject_type: "FinanceAccount",
                subject_id: Some(id),
                subject_key: None,
                metadata: json!({"kind": kind}),
            },
        )
        .await?;
        Ok(id)
    })
    .await
}

pub async fn deactivate_account(firm_id: i64, id: i64, audit_user_id: i64) -> laravel::Result<()> {
    set_account_active(firm_id, id, false, audit_user_id).await
}

pub async fn reactivate_account(firm_id: i64, id: i64, audit_user_id: i64) -> laravel::Result<()> {
    set_account_active(firm_id, id, true, audit_user_id).await
}

async fn set_account_active(firm_id: i64, id: i64, active: bool, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id = $1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query("SELECT id FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query("UPDATE finance_accounts SET active = $1, updated_at = now() WHERE firm_id = $2 AND id = $3")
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
        tx.query("SELECT id FROM firms WHERE id = $1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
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
        let exists = tx
            .query("SELECT id FROM firms WHERE id = $1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?;
        if exists.is_empty() {
            return Err(laravel::abort(404));
        }
        let current = tx
            .query("SELECT nature FROM finance_categories WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(id)
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if current != nature
            && !tx
                .query("SELECT EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = $1 AND category_id = $2)")
                .bind(firm_id)
                .bind(id)
                .scalar::<bool>()
                .await?
                .unwrap_or(false)
        {
            tx.query(
                "UPDATE finance_categories SET name = $1, active = $2, nature = $3 WHERE firm_id = $4 AND id = $5",
            )
            .bind(name)
            .bind(active)
            .bind(nature)
            .bind(firm_id)
            .bind(id)
            .update()
            .await?;
        } else if current != nature {
            let mut errors = InvalidInput::new();
            errors.add(
                "nature",
                "A natureza não pode ser alterada após o primeiro lançamento nesta categoria.",
            );
            return Err(errors.into());
        } else {
            tx.query("UPDATE finance_categories SET name = $1, active = $2 WHERE firm_id = $3 AND id = $4")
                .bind(name)
                .bind(active)
                .bind(firm_id)
                .bind(id)
                .update()
                .await?;
        }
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

pub async fn update_fiscal_profile(
    firm_id: i64,
    legal_form: &str,
    tax_regime: &str,
    revenue_recognition: &str,
    explicit_recognition_override: bool,
    audit_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id = $1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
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

/// Creates an append-only ledger row. Rule 8 separation and same-firm links are checked before commit.
pub async fn create_entry(firm_id: i64, input: NewEntry<'_>) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        ensure_manual_entry_category_allowed(tx, firm_id, input.category_id).await?;
        create_entry_tx(tx, firm_id, input).await
    })
    .await
}

pub(crate) async fn ensure_manual_entry_category_allowed(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    category_id: i64,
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
        let mut errors = InvalidInput::new();
        errors.add(
            "category_id",
            "Esta categoria é reservada a fluxos financeiros vinculados e não pode ser lançada manualmente.",
        );
        return Err(errors.into());
    }
    Ok(())
}

pub(crate) async fn create_entry_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    input: NewEntry<'_>,
) -> laravel::Result<i64> {
    let encrypted = crypt::encrypt_string(input.description)?;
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
        let mut errors = InvalidInput::new();
        errors.add("account_id", "Selecione uma conta e categoria ativos.");
        return Err(errors.into());
    }
    if legal_form != "autonomo_pf" && category.0 == "despesa_pessoal" {
        return Err(personal_expense_error());
    }
    let id = tx
        .query(
            "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
             occurred_on, competence_month, description, created_by)
             VALUES ($1, $2, $3, $4, $5, $6::date, $7::date, $8, $9) RETURNING id",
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
        .insert_returning_id()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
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
    audit_tx(
        tx,
        AuditEvent {
            firm_id,
            user_id: input.audit_user_id,
            action: "finance.entry.created",
            subject_type: "FinanceEntry",
            subject_id: Some(id),
            subject_key: None,
            metadata: json!({"kind": input.direction}),
        },
    )
    .await?;
    Ok(id)
}

pub async fn reverse_entry(
    firm_id: i64,
    id: i64,
    reason: &str,
    created_by: i64,
    audit_user_id: i64,
    occurred_on: &str,
) -> laravel::Result<i64> {
    db::transaction(async |tx| reverse_entry_tx(tx, firm_id, id, reason, created_by, audit_user_id, occurred_on).await)
        .await
}

pub(crate) struct ReverseEntryText<'a> {
    pub reason: &'a str,
    pub description: &'a str,
}

pub(crate) async fn reverse_entry_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    id: i64,
    reason: &str,
    created_by: i64,
    audit_user_id: i64,
    occurred_on: &str,
) -> laravel::Result<i64> {
    reverse_entry_tx_with_text(
        tx,
        firm_id,
        id,
        ReverseEntryText {
            reason,
            description: "Estorno de lançamento",
        },
        created_by,
        audit_user_id,
        occurred_on,
    )
    .await
}

pub(crate) async fn reverse_entry_tx_with_text(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    id: i64,
    text: ReverseEntryText<'_>,
    created_by: i64,
    audit_user_id: i64,
    occurred_on: &str,
) -> laravel::Result<i64> {
    if text.reason.trim().is_empty() || text.reason.chars().count() > 160 {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Informe um motivo para o estorno (até 160 caracteres).");
        return Err(errors.into());
    }
    let snapshot = tx
        .query("SELECT account_id, category_id, transfer_group_id::text FROM finance_entries WHERE firm_id = $1 AND id = $2")
        .bind(firm_id)
        .bind(id)
        .select_one_as::<(i64, i64, Option<String>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let client_fund_entry = tx
        .query(
            "SELECT EXISTS(
                SELECT 1 FROM finance_entries target WHERE target.firm_id=$1 AND target.id=$2 AND (
                    target.id IN (
                        SELECT r.entry_id FROM client_fund_receipts r WHERE r.firm_id=$1
                        UNION SELECT i.payout_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1
                        UNION SELECT i.fee_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.fee_entry_id IS NOT NULL
                        UNION SELECT i.fee_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.fee_liability_entry_id IS NOT NULL
                        UNION SELECT i.expense_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.expense_liability_entry_id IS NOT NULL
                        UNION SELECT i.tax_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.tax_liability_entry_id IS NOT NULL
                        UNION SELECT e.entry_id FROM client_fund_statement_expenses e WHERE e.firm_id=$1
                    ) OR target.reverses_entry_id IN (
                        SELECT r.entry_id FROM client_fund_receipts r WHERE r.firm_id=$1
                        UNION SELECT i.payout_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1
                        UNION SELECT i.fee_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.fee_entry_id IS NOT NULL
                        UNION SELECT i.fee_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.fee_liability_entry_id IS NOT NULL
                        UNION SELECT i.expense_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.expense_liability_entry_id IS NOT NULL
                        UNION SELECT i.tax_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id=$1 AND i.tax_liability_entry_id IS NOT NULL
                        UNION SELECT e.entry_id FROM client_fund_statement_expenses e WHERE e.firm_id=$1
                    )
                )
            ) AND current_setting('actaz.client_fund_reversal',true) IS DISTINCT FROM 'on'",
        )
        .bind(firm_id)
        .bind(id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if client_fund_entry {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Lançamentos de valores de terceiros só podem ser estornados pela reversão do recibo ou da prestação de contas.");
        return Err(errors.into());
    }
    tx.query("SELECT legal_form FROM firms WHERE id = $1 FOR SHARE")
        .bind(firm_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM finance_categories WHERE firm_id = $1 AND id = $2 FOR SHARE")
        .bind(firm_id)
        .bind(snapshot.1)
        .select_as::<(i64,)>()
        .await?;
    let account_ids = if let Some(group) = &snapshot.2 {
        tx.query("SELECT DISTINCT account_id FROM finance_entries WHERE firm_id = $1 AND transfer_group_id::text = $2 ORDER BY account_id")
            .bind(firm_id)
            .bind(group)
            .select_as::<(i64,)>()
            .await?
            .into_iter()
            .map(|row| row.0)
            .collect::<Vec<_>>()
    } else {
        vec![snapshot.0]
    };
    for account_id in account_ids {
        tx.query("SELECT id FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
            .bind(firm_id)
            .bind(account_id)
            .select_as::<(i64,)>()
            .await?;
    }
    let mut originals = if let Some(group) = snapshot.2 {
        tx.query("SELECT id, account_id, category_id, amount_cents, direction FROM finance_entries WHERE firm_id = $1 AND transfer_group_id::text = $2 ORDER BY id FOR UPDATE")
            .bind(firm_id)
            .bind(group)
            .select_as::<(i64, i64, i64, i64, String)>()
            .await?
    } else {
        tx.query("SELECT id, account_id, category_id, amount_cents, direction FROM finance_entries WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(id)
            .select_as::<(i64, i64, i64, i64, String)>()
            .await?
    };
    if originals.is_empty() || !originals.iter().any(|row| row.0 == id) {
        return Err(laravel::abort(404));
    }
    for (original_id, ..) in &originals {
        if tx
            .query("SELECT EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id = $1 AND entry_id = $2 AND reversed_by_entry_id IS NULL)")
            .bind(firm_id)
            .bind(original_id)
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
        {
            let mut errors = InvalidInput::new();
            errors.add("reason", "Esta baixa deve ser estornada pela tela do título.");
            return Err(errors.into());
        }
    }
    if originals.len() > 1 {
        originals.sort_by_key(|row| row.0);
    }
    let mut already_reversed = false;
    for (original_id, ..) in &originals {
        already_reversed |= tx
            .query("SELECT EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = $1 AND reverses_entry_id = $2)")
            .bind(firm_id)
            .bind(original_id)
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
    }
    if already_reversed {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Este lançamento já foi estornado.");
        return Err(errors.into());
    }
    for (original_id, ..) in &originals {
        let matched = tx
            .query("SELECT EXISTS (SELECT 1 FROM bank_reconciliation_matches WHERE firm_id = $1 AND entry_id = $2 AND unmatched_at IS NULL)")
            .bind(firm_id)
            .bind(original_id)
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if matched {
            let mut errors = InvalidInput::new();
            errors.add(
                "reason",
                "Desfaça a conciliação bancária antes de estornar este lançamento.",
            );
            return Err(errors.into());
        }
    }
    let reversal_group = if originals.len() == 2 {
        Some(
            tx.query("SELECT gen_random_uuid()::text")
                .scalar::<String>()
                .await?
                .ok_or_else(|| laravel::abort(500))?,
        )
    } else {
        None
    };
    let encrypted_description = crypt::encrypt_string(text.description)?;
    let encrypted_reason = crypt::encrypt_string(text.reason)?;
    let mut clicked_reversal_id = None;
    for (original_id, account_id, category_id, amount_cents, direction) in originals {
        let reverse_direction = if direction == "entrada" { "saida" } else { "entrada" };
        let reversal_id = tx
            .query(
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
                 occurred_on, competence_month, description, created_by, reverses_entry_id,
                 reversal_reason_encrypted, transfer_group_id)
                 VALUES ($1, $2, $3, $4, $5, $6::date, date_trunc('month', $6::date)::date, $7, $8, $9, $10, $11::uuid)
                 RETURNING id",
            )
            .bind(firm_id)
            .bind(account_id)
            .bind(category_id)
            .bind(amount_cents)
            .bind(reverse_direction)
            .bind(occurred_on)
            .bind(&encrypted_description)
            .bind(created_by)
            .bind(original_id)
            .bind(&encrypted_reason)
            .bind(reversal_group.as_deref())
            .insert_returning_id()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        if original_id == id {
            clicked_reversal_id = Some(reversal_id);
        }
    }
    let reversal_id = clicked_reversal_id.ok_or_else(|| laravel::abort(500))?;
    audit_tx(
        tx,
        AuditEvent {
            firm_id,
            user_id: audit_user_id,
            action: "finance.entry.reversed",
            subject_type: "FinanceEntry",
            subject_id: Some(reversal_id),
            subject_key: None,
            metadata: json!({"reverses_entry_id": id}),
        },
    )
    .await?;
    Ok(reversal_id)
}

/// Creates both sides of a transfer under one transaction and returns its stable group id.
pub async fn transfer(firm_id: i64, input: NewTransfer<'_>) -> laravel::Result<String> {
    if input.amount_cents <= 0 || input.from_account == input.to_account {
        let mut errors = InvalidInput::new();
        errors.add("amount_brl", "Use contas diferentes e informe um valor positivo.");
        return Err(errors.into());
    }
    let encrypted = crypt::encrypt_string(input.description)?;
    db::transaction(async |tx| {
        tx.query("SELECT legal_form FROM firms WHERE id = $1 FOR SHARE")
            .bind(firm_id)
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let category_id = tx
            .query("SELECT id FROM finance_categories WHERE firm_id = $1 AND code = 'transferencia_contas' AND nature = 'transferencia' AND active FOR SHARE")
            .bind(firm_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let account_ids = if input.from_account < input.to_account {
            [input.from_account, input.to_account]
        } else {
            [input.to_account, input.from_account]
        };
        let mut active_count = 0;
        for account_id in account_ids {
            active_count += i64::from(tx
                .query("SELECT active FROM finance_accounts WHERE firm_id = $1 AND id = $2 FOR SHARE")
                .bind(firm_id)
                .bind(account_id)
                .scalar::<bool>()
                .await?
                .unwrap_or(false));
        }
        if active_count != 2 {
            let mut errors = InvalidInput::new();
            errors.add("from_account_id", "Selecione duas contas ativas.");
            return Err(errors.into());
        }
        let group_id = tx
            .query("SELECT gen_random_uuid()::text")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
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
            .bind(&encrypted)
            .bind(input.created_by)
            .bind(&group_id)
            .insert()
            .await?;
        }
        audit_tx(
            tx,
            AuditEvent {
                firm_id,
                user_id: input.audit_user_id,
                action: "finance.transfer.created",
                subject_type: "FinanceTransfer",
                subject_id: None,
                subject_key: Some(&group_id),
                metadata: json!({"kind": "transferencia"}),
            },
        )
        .await?;
        Ok(group_id)
    })
    .await
}

pub async fn book(firm_id: i64, from: &str, until: &str) -> laravel::Result<Vec<BookRow>> {
    db::query!(
        "SELECT c.code AS category_code, c.name AS category_name, e.direction,
        SUM(e.amount_cents)::text AS total_cents
        FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
        WHERE e.firm_id = {firm_id} AND e.occurred_on >= ({from} || '-01')::date
          AND e.occurred_on < (({until} || '-01')::date + INTERVAL '1 month')
          AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal')
        GROUP BY c.code, c.name, e.direction ORDER BY c.name, e.direction"
    )
    .select_as::<BookRow>()
    .await
}

/// Strict pt-BR currency parser used by finance entry and transfer forms (rules 8 and 20).
pub fn parse_brl_cents(value: &str) -> Option<i64> {
    let value = value.trim();
    let (reais, cents) = value
        .split_once(',')
        .map_or((value, ""), |(reais, cents)| (reais, cents));
    if (value.contains(',') && cents.is_empty()) || cents.len() > 2 || !cents.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let digits = if reais.bytes().all(|byte| byte.is_ascii_digit()) {
        reais.to_owned()
    } else {
        let groups = reais.split('.').collect::<Vec<_>>();
        if groups.len() < 2
            || !(1..=3).contains(&groups[0].len())
            || !groups[0].bytes().all(|byte| byte.is_ascii_digit())
            || groups[1..]
                .iter()
                .any(|group| group.len() != 3 || !group.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return None;
        }
        groups.concat()
    };
    if digits.is_empty() {
        return None;
    }
    let reais = digits.parse::<i128>().ok()?;
    let cents = if cents.is_empty() {
        0
    } else if cents.len() == 1 {
        cents.parse::<i128>().ok()?.checked_mul(10)?
    } else {
        cents.parse::<i128>().ok()?
    };
    i64::try_from(reais.checked_mul(100)?.checked_add(cents)?).ok()
}

pub fn checked_total(rows: &[BookRow], direction: &str) -> Option<String> {
    rows.iter()
        .filter(|row| row.direction == direction)
        .try_fold(0_i128, |total, row| {
            total.checked_add(row.total_cents.parse::<i128>().ok()?)
        })
        .map(|total| total.to_string())
}

/// Re-wrap account numbers and encrypted descriptions under the current key (rule 20; `sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<(u64, u64, u64)> {
    let account_count = rotate_account_numbers().await?;
    let description_count = rotate_descriptions().await?;
    let bank_memo_count = crate::services::bank_reconciliation::rotate_memos().await?;
    Ok((account_count, description_count, bank_memo_count))
}

async fn rotate_account_numbers() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let rows = tx
            .query("SELECT id, firm_id, account_number_encrypted FROM finance_accounts WHERE account_number_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        let mut count = 0;
        for (id, firm_id, value) in rows {
            if value.uses_previous_key() {
                let encrypted = crypt::encrypt_string(value.as_str())?;
                tx.query("UPDATE finance_accounts SET account_number_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(encrypted)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                count += 1;
            }
        }
        Ok(count)
    })
    .await
}

async fn rotate_descriptions() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.finance_description_rotation = 'on'")
            .statement()
            .await?;
        let rows = tx
            .query("SELECT id, firm_id, description FROM finance_entries ORDER BY id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        let mut count = 0;
        for (id, firm_id, value) in rows {
            if value.uses_previous_key() {
                let encrypted = crypt::encrypt_string(value.as_str())?;
                tx.query("UPDATE finance_entries SET description = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(encrypted)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                count += 1;
            }
        }
        let reversals = tx
            .query("SELECT id, firm_id, reversal_reason_encrypted FROM finance_entries WHERE reversal_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        for (id, firm_id, value) in reversals {
            if value.uses_previous_key() {
                tx.query("UPDATE finance_entries SET reversal_reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(crypt::encrypt_string(value.as_str())?)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                count += 1;
            }
        }
        let titles = tx
            .query("SELECT id, firm_id, description FROM finance_titles ORDER BY id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        let mut title_count = 0;
        tx.query("SET LOCAL actaz.finance_title_description_rotation = 'on'")
            .statement()
            .await?;
        for (id, firm_id, value) in titles {
            if value.uses_previous_key() {
                let encrypted = crypt::encrypt_string(value.as_str())?;
                tx.query("UPDATE finance_titles SET description = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(encrypted)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                title_count += 1;
            }
        }
        let cancellation_reasons = tx
            .query("SELECT id, firm_id, cancellation_reason_encrypted FROM finance_titles WHERE cancellation_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64, i64, Encrypted<String>)>()
            .await?;
        for (id, firm_id, value) in cancellation_reasons {
            if value.uses_previous_key() {
                tx.query("UPDATE finance_titles SET cancellation_reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(crypt::encrypt_string(value.as_str())?)
                    .bind(firm_id)
                    .bind(id)
                    .update()
                    .await?;
                title_count += 1;
            }
        }
        count += title_count;
        Ok(count)
    })
    .await
}

#[derive(Debug, Serialize, FromRow)]
pub struct FinanceTitle {
    pub id: i64,
    pub kind: String,
    pub category_id: i64,
    pub category_name: String,
    pub default_account_id: Option<i64>,
    pub description: String,
    pub document_number: Option<String>,
    pub issued_on: String,
    pub due_on: String,
    pub competence_month: String,
    pub amount_cents: String,
    pub paid_cents: String,
    pub outstanding_cents: String,
    pub status: String,
    pub overdue: bool,
    pub installment_index: Option<i16>,
    pub installment_total: Option<i16>,
    #[serde(skip)]
    pub contact_id: Option<i64>,
    pub contact_name: Option<String>,
    pub contact_email_available: bool,
    pub contact_phone_available: bool,
    #[serde(skip)]
    pub legal_case_id: Option<i64>,
    pub case_reference: Option<String>,
}

#[derive(FromRow)]
struct StoredFinanceTitle {
    id: i64,
    kind: String,
    category_id: i64,
    category_name: String,
    default_account_id: Option<i64>,
    description: Encrypted<String>,
    document_number: Option<String>,
    issued_on: String,
    due_on: String,
    competence_month: String,
    amount_cents: i64,
    paid_cents: i64,
    status: String,
    overdue: bool,
    installment_index: Option<i16>,
    installment_total: Option<i16>,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    contact_email_available: bool,
    contact_phone_available: bool,
    legal_case_id: Option<i64>,
    case_reference: Option<String>,
}

pub struct NewTitle<'a> {
    pub kind: &'a str,
    pub category_id: i64,
    pub default_account_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub description: &'a str,
    pub document_number: Option<&'a str>,
    pub issued_on: &'a str,
    pub due_on: &'a str,
    pub competence_month: &'a str,
    pub amount_cents: i64,
    pub installments: u8,
    pub created_by: i64,
    pub audit_user_id: i64,
}

pub struct NewSettlement<'a> {
    pub account_id: i64,
    pub principal_cents: i64,
    pub acrescimo_cents: i64,
    pub desconto_cents: i64,
    pub paid_on: &'a str,
    pub created_by: i64,
    pub audit_user_id: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct TitleSettlement {
    pub id: i64,
    pub title_id: i64,
    pub entry_id: i64,
    pub principal_cents: String,
    pub acrescimo_cents: String,
    pub desconto_cents: String,
    pub entry_amount_cents: String,
    pub paid_on: String,
    pub reversed: bool,
}

#[derive(FromRow)]
struct StoredTitleSettlement {
    id: i64,
    title_id: i64,
    entry_id: i64,
    principal_cents: i64,
    acrescimo_cents: i64,
    desconto_cents: i64,
    entry_amount_cents: i64,
    paid_on: String,
    reversed: bool,
}

pub async fn title_settlements(firm_id: i64, kind: &str) -> laravel::Result<Vec<TitleSettlement>> {
    let rows = db::query!(
        "SELECT s.id,s.title_id,s.entry_id,s.principal_cents,s.acrescimo_cents,s.desconto_cents,
        e.amount_cents AS entry_amount_cents,s.paid_on::text AS paid_on,s.reversed_by_entry_id IS NOT NULL AS reversed
        FROM finance_title_settlements s JOIN finance_entries e ON e.firm_id=s.firm_id AND e.id=s.entry_id
        JOIN finance_titles t ON t.firm_id=s.firm_id AND t.id=s.title_id
        WHERE s.firm_id={firm_id} AND t.kind={kind} ORDER BY s.paid_on DESC,s.id DESC"
    )
    .select_as::<StoredTitleSettlement>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| TitleSettlement {
            id: row.id,
            title_id: row.title_id,
            entry_id: row.entry_id,
            principal_cents: row.principal_cents.to_string(),
            acrescimo_cents: row.acrescimo_cents.to_string(),
            desconto_cents: row.desconto_cents.to_string(),
            entry_amount_cents: row.entry_amount_cents.to_string(),
            paid_on: row.paid_on,
            reversed: row.reversed,
        })
        .collect())
}

pub async fn create_titles(firm_id: i64, input: NewTitle<'_>) -> laravel::Result<Vec<i64>> {
    db::transaction(async |tx| create_titles_tx(tx, firm_id, input).await).await
}

fn expected_title_nature(kind: &str, category_code: &str) -> Option<&'static str> {
    match (kind, category_code) {
        (_, "sucumbencia_devida_advogado" | "sucumbencia_pendente_rateio") => Some("passivo_terceiros"),
        ("pagar", _) => Some("despesa"),
        ("receber", _) => Some("receita"),
        _ => None,
    }
}

pub(crate) async fn create_titles_tx(
    tx: &mut AnyTransaction<'_>,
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
    tx: &mut AnyTransaction<'_>,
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
    tx: &mut AnyTransaction<'_>,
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

pub async fn titles(firm_id: i64, kind: &str) -> laravel::Result<Vec<FinanceTitle>> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let rows = db::query!(
        "SELECT t.id, t.kind, t.category_id, c.name AS category_name, t.default_account_id, t.description,
         t.document_number, t.issued_on::text AS issued_on, t.due_on::text AS due_on,
         t.competence_month::text AS competence_month, t.amount_cents,
         COALESCE(sum(s.principal_cents) FILTER (WHERE s.reversed_by_entry_id IS NULL), 0)::bigint AS paid_cents,
         t.status, (t.due_on < {today}::date AND t.status NOT IN ('quitado','cancelado')) AS overdue,
         t.installment_index, t.installment_total, l.contact_id, ct.name AS contact_name,
         (ct.email IS NOT NULL) AS contact_email_available,(ct.phone IS NOT NULL) AS contact_phone_available,l.legal_case_id,
         NULL::text AS case_reference
         FROM finance_titles t JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
         LEFT JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
         LEFT JOIN contacts ct ON ct.firm_id=l.firm_id AND ct.id=l.contact_id
         LEFT JOIN finance_title_settlements s ON s.firm_id=t.firm_id AND s.title_id=t.id
         WHERE t.firm_id={firm_id} AND t.kind={kind}
         GROUP BY t.id,c.name,l.contact_id,ct.name,ct.email,ct.phone,l.legal_case_id
         ORDER BY t.due_on,t.id"
    )
    .select_as::<StoredFinanceTitle>()
    .await?;
    rows.into_iter()
        .map(|row| {
            let outstanding = row
                .amount_cents
                .checked_sub(row.paid_cents)
                .ok_or_else(|| laravel::abort(500))?;
            Ok(FinanceTitle {
                id: row.id,
                kind: row.kind,
                category_id: row.category_id,
                category_name: row.category_name,
                default_account_id: row.default_account_id,
                description: row.description.as_str().to_owned(),
                document_number: row.document_number,
                issued_on: row.issued_on,
                due_on: row.due_on,
                competence_month: row.competence_month,
                amount_cents: row.amount_cents.to_string(),
                paid_cents: row.paid_cents.to_string(),
                outstanding_cents: outstanding.to_string(),
                status: row.status,
                overdue: row.overdue,
                installment_index: row.installment_index,
                installment_total: row.installment_total,
                contact_id: row.contact_id,
                contact_name: row.contact_name,
                contact_email_available: row.contact_email_available,
                contact_phone_available: row.contact_phone_available,
                legal_case_id: row.legal_case_id,
                case_reference: row.case_reference,
            })
        })
        .collect()
}

pub async fn settle_title(firm_id: i64, title_id: i64, input: NewSettlement<'_>) -> laravel::Result<i64> {
    db::transaction(async |tx| settle_title_tx(tx, firm_id, title_id, input).await).await
}

pub struct ProviderSettlement<'a> {
    pub provider: &'a str,
    pub provider_payment_id: &'a str,
    pub charge_id: i64,
    pub net_cents: i64,
}

pub enum ProviderSettlementOutcome {
    Settled(i64),
    RequiresReconciliation { late_after_cancellation: bool },
}

pub async fn settle_provider_charge(
    firm_id: i64,
    title_id: i64,
    input: NewSettlement<'_>,
    provider: ProviderSettlement<'_>,
) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        match settle_title_tx_source(tx, firm_id, title_id, input, "client", None, Some(provider)).await? {
            ProviderSettlementOutcome::Settled(entry_id) => Ok(entry_id),
            ProviderSettlementOutcome::RequiresReconciliation { .. } => {
                let mut errors = InvalidInput::new();
                errors.add("title_id", "Este recebimento exige conciliação manual.");
                Err(errors.into())
            }
        }
    })
    .await
}

/// Books a provider receipt inside the caller's transaction so the receipt, fee, charge, and inbox commit together.
pub async fn settle_provider_charge_in_transaction(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
    input: NewSettlement<'_>,
    provider: ProviderSettlement<'_>,
) -> laravel::Result<ProviderSettlementOutcome> {
    settle_title_tx_source(tx, firm_id, title_id, input, "client", None, Some(provider)).await
}

pub(crate) async fn settle_title_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
    input: NewSettlement<'_>,
) -> laravel::Result<i64> {
    settlement_entry_id(settle_title_tx_source(tx, firm_id, title_id, input, "client", None, None).await?)
}

pub(crate) async fn settle_title_from_opponent_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
    expense_id: i64,
    input: NewSettlement<'_>,
) -> laravel::Result<i64> {
    settlement_entry_id(
        settle_title_tx_source(tx, firm_id, title_id, input, "opposing_party", Some(expense_id), None).await?,
    )
}

fn settlement_entry_id(outcome: ProviderSettlementOutcome) -> laravel::Result<i64> {
    match outcome {
        ProviderSettlementOutcome::Settled(entry_id) => Ok(entry_id),
        ProviderSettlementOutcome::RequiresReconciliation { .. } => {
            let mut errors = InvalidInput::new();
            errors.add("title_id", "Este título não pode receber baixa.");
            Err(errors.into())
        }
    }
}

async fn settle_title_tx_source(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
    input: NewSettlement<'_>,
    source: &str,
    opposing_expense_id: Option<i64>,
    provider: Option<ProviderSettlement<'_>>,
) -> laravel::Result<ProviderSettlementOutcome> {
    if input.principal_cents <= 0 || input.acrescimo_cents < 0 || input.desconto_cents < 0 {
        let mut errors = InvalidInput::new();
        errors.add(
            "principal_brl",
            "Informe valores positivos ou zero para acréscimos e descontos.",
        );
        return Err(errors.into());
    }
    let Some(amount) = input
        .principal_cents
        .checked_add(input.acrescimo_cents)
        .and_then(|value| value.checked_sub(input.desconto_cents))
        .filter(|value| *value > 0)
    else {
        let mut errors = InvalidInput::new();
        errors.add("principal_brl", "O valor líquido da baixa deve ser maior que zero.");
        return Err(errors.into());
    };
    if let Some(provider) = provider.as_ref()
        && (provider.net_cents < 0 || provider.net_cents > amount)
    {
        let mut errors = InvalidInput::new();
        errors.add("principal_brl", "O valor líquido informado pelo provedor é inválido.");
        return Err(errors.into());
    }
    let encrypted = crypt::encrypt_string("Baixa de título")?;
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let snapshot = tx
        .query("SELECT category_id, kind, competence_month::text FROM finance_titles WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(i64, String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let category = tx
        .query("SELECT nature,code,active FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(snapshot.0)
        .select_one_as::<(String, String, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let account = tx
        .query("SELECT kind,active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(input.account_id)
        .select_one_as::<(String, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !account.1 || !category.2 {
        let mut errors = InvalidInput::new();
        errors.add("account_id", "Selecione uma conta e categoria ativas.");
        return Err(errors.into());
    }
    let title = tx
        .query("SELECT amount_cents,status,kind,category_id,competence_month::text FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(i64, String, String, i64, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    crate::services::case_expenses::lock_title_expenses_tx(tx, firm_id, title_id).await?;
    let sucumbencia_title = tx
        .query("SELECT EXISTS(SELECT 1 FROM case_fee_event_titles ft JOIN case_fee_events e ON e.firm_id=ft.firm_id AND e.id=ft.event_id
            WHERE ft.firm_id=$1 AND ft.finance_title_id=$2 AND e.event_kind='sucumbencia')")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if sucumbencia_title && input.desconto_cents > 0 {
        let mut errors = InvalidInput::new();
        errors.add(
            "desconto_brl",
            "Não aplique descontos em honorários de sucumbência; os valores recíprocos devem permanecer independentes.",
        );
        return Err(errors.into());
    }
    let provider_charge_status = if let Some(provider) = provider.as_ref() {
        Some(
            tx.query("SELECT status FROM finance_charges WHERE firm_id=$1 AND id=$2 AND title_id=$3 FOR UPDATE")
                .bind(firm_id)
                .bind(provider.charge_id)
                .bind(title_id)
                .scalar::<String>()
                .await?
                .ok_or_else(|| laravel::abort(404))?,
        )
    } else {
        None
    };
    if let Some(provider) = provider.as_ref()
        && let Some(entry_id) = tx
            .query("SELECT entry_id FROM finance_charge_settlements WHERE firm_id=$1 AND provider=$2 AND provider_payment_id=$3 AND kind='receipt'")
            .bind(firm_id)
            .bind(provider.provider)
            .bind(provider.provider_payment_id)
            .scalar::<i64>()
            .await?
    {
        return Ok(ProviderSettlementOutcome::Settled(entry_id));
    }
    let late_after_cancellation = provider_charge_status
        .as_deref()
        .is_some_and(|status| matches!(status, "cancelado" | "cancelamento_pendente" | "pago_apos_cancelamento"));
    if late_after_cancellation {
        return Ok(ProviderSettlementOutcome::RequiresReconciliation {
            late_after_cancellation: true,
        });
    }
    if provider_charge_status.as_deref().is_some_and(|status| {
        matches!(
            status,
            "recebido" | "pago_simulado" | "refundado" | "requer_conciliacao"
        )
    }) {
        return Ok(ProviderSettlementOutcome::RequiresReconciliation {
            late_after_cancellation: false,
        });
    }
    let expected_direction = if title.2 == "pagar" { "saida" } else { "entrada" };
    if title.1 == "cancelado"
        || expected_title_nature(&title.2, &category.1).is_none_or(|expected| category.0 != expected)
    {
        let mut errors = InvalidInput::new();
        errors.add("title_id", "Este título não pode receber baixa.");
        return Err(errors.into());
    }
    if provider.is_some() && (title.2 != "receber" || !matches!(title.1.as_str(), "aberto" | "parcial")) {
        return Ok(ProviderSettlementOutcome::RequiresReconciliation {
            late_after_cancellation: false,
        });
    }
    if provider.is_some() && account.0 != "banco" {
        let mut errors = InvalidInput::new();
        errors.add("account_id", "Selecione uma conta bancária ativa.");
        return Err(errors.into());
    }
    if title.1 == "cancelado" {
        let mut errors = InvalidInput::new();
        errors.add("title_id", "Este título não pode receber baixa.");
        return Err(errors.into());
    }
    let paid = tx
        .query("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    if paid
        .checked_add(input.principal_cents)
        .is_none_or(|total| total > title.0)
    {
        if provider.is_some() {
            return Ok(ProviderSettlementOutcome::RequiresReconciliation {
                late_after_cancellation: false,
            });
        }
        let mut errors = InvalidInput::new();
        errors.add("principal_brl", "A baixa excede o saldo do título.");
        return Err(errors.into());
    }
    let link = tx
        .query("SELECT contact_id,legal_case_id FROM finance_title_links WHERE firm_id=$1 AND title_id=$2")
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(Option<i64>, Option<i64>)>()
        .await?;
    let entry_id = tx
        .query("INSERT INTO finance_entries (firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by) VALUES ($1,$2,$3,$4,$5,$6::date,$7::date,$8,$9) RETURNING id")
        .bind(firm_id)
        .bind(input.account_id)
        .bind(title.3)
        .bind(amount)
        .bind(expected_direction)
        .bind(input.paid_on)
        .bind(&title.4)
        .bind(&encrypted)
        .bind(input.created_by)
        .insert_returning_id()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    if let Some((contact_id, legal_case_id)) = link {
        tx.query("INSERT INTO finance_entry_links(firm_id,entry_id,contact_id,legal_case_id) VALUES($1,$2,$3,$4)")
            .bind(firm_id)
            .bind(entry_id)
            .bind(contact_id)
            .bind(legal_case_id)
            .insert()
            .await?;
    }
    let settlement_id = tx
        .query("INSERT INTO finance_title_settlements(firm_id,title_id,entry_id,principal_cents,acrescimo_cents,desconto_cents,paid_on) VALUES($1,$2,$3,$4,$5,$6,$7::date) RETURNING id")
        .bind(firm_id)
        .bind(title_id)
        .bind(entry_id)
        .bind(input.principal_cents)
        .bind(input.acrescimo_cents)
        .bind(input.desconto_cents)
        .bind(input.paid_on)
        .insert_returning_id()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    crate::services::case_expenses::allocate_settlement_tx(
        tx,
        firm_id,
        title_id,
        settlement_id,
        input.principal_cents,
        source,
        opposing_expense_id,
    )
    .await?;
    crate::services::case_expenses::sync_title_lifecycle_tx(tx, firm_id, title_id).await?;
    crate::services::case_fees::sync_event_after_title_settlement_tx(
        tx,
        firm_id,
        title_id,
        input.paid_on,
        input.created_by,
        input.audit_user_id,
    )
    .await?;
    if let Some(provider) = provider.as_ref() {
        tx.query("INSERT INTO finance_charge_settlements(firm_id,charge_id,provider,provider_payment_id,kind,entry_id) VALUES($1,$2,$3,$4,'receipt',$5)")
            .bind(firm_id)
            .bind(provider.charge_id)
            .bind(provider.provider)
            .bind(provider.provider_payment_id)
            .bind(entry_id)
            .insert()
            .await?;
        let fee_cents = amount - provider.net_cents;
        if fee_cents > 0 {
            let fee_category_id = tx
                .query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='tarifas_bancarias' AND nature='despesa' AND active=TRUE")
                .bind(firm_id)
                .scalar::<i64>()
                .await?
                .ok_or_else(|| laravel::abort(500))?;
            let fee_description = crypt::encrypt_string("Tarifa bancária — cobrança via provedor")?;
            let fee_entry_id = tx
                .query("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by) VALUES($1,$2,$3,$4,'saida',$5::date,$6::date,$7,$8) RETURNING id")
                .bind(firm_id)
                .bind(input.account_id)
                .bind(fee_category_id)
                .bind(fee_cents)
                .bind(input.paid_on)
                .bind(&title.4)
                .bind(fee_description)
                .bind(input.created_by)
                .insert_returning_id()
                .await?
                .ok_or_else(|| laravel::abort(500))?;
            tx.query("INSERT INTO finance_charge_settlements(firm_id,charge_id,provider,provider_payment_id,kind,entry_id) VALUES($1,$2,$3,$4,'fee',$5)")
                .bind(firm_id)
                .bind(provider.charge_id)
                .bind(provider.provider)
                .bind(provider.provider_payment_id)
                .bind(fee_entry_id)
                .insert()
                .await?;
        }
    }
    if paid.checked_add(input.principal_cents) == Some(title.0) {
        tx.query(
            "UPDATE collection_outbox SET status='cancelado' WHERE firm_id=$1 AND title_id=$2 AND status='pendente'",
        )
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
        tx.query("UPDATE collection_reminders SET active=false WHERE firm_id=$1 AND title_id=$2 AND active=true")
            .bind(firm_id)
            .bind(title_id)
            .update()
            .await?;
        if provider.is_none() {
            crate::services::payments::cancel_title_charges_tx(tx, firm_id, title_id).await?;
        }
    }
    audit_tx(
        tx,
        AuditEvent {
            firm_id,
            user_id: input.audit_user_id,
            action: "finance.title.settled",
            subject_type: "FinanceTitle",
            subject_id: Some(title_id),
            subject_key: None,
            metadata: json!({"kind": title.2}),
        },
    )
    .await?;
    Ok(ProviderSettlementOutcome::Settled(entry_id))
}

pub async fn cancel_title(firm_id: i64, title_id: i64, reason: &str, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        cancel_title_in_transaction(tx, firm_id, title_id, reason, audit_user_id).await
    })
    .await
}

/// Cancel a title inside a caller-owned transaction (used by atomic invoice cancellation).
pub async fn cancel_title_in_transaction(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
    reason: &str,
    audit_user_id: i64,
) -> laravel::Result<()> {
    let encrypted_reason = crypt::encrypt_string(reason.trim())?;
    cancel_title_in_transaction_with_encrypted_reason(tx, firm_id, title_id, reason, &encrypted_reason, audit_user_id)
        .await
}

pub(crate) async fn cancel_title_in_transaction_with_encrypted_reason(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
    reason: &str,
    encrypted_reason: &str,
    audit_user_id: i64,
) -> laravel::Result<()> {
    let row = tx
        .query("SELECT kind,status FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(title_id)
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let fee_linked = tx
        .query("SELECT EXISTS(SELECT 1 FROM case_fee_event_titles WHERE firm_id=$1 AND finance_title_id=$2)")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    let fee_event_cancel_in_progress = tx
        .query("SELECT COALESCE(current_setting('actaz.case_fee_title_cancel',true),'')='on'")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if fee_linked && !fee_event_cancel_in_progress {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Use o cancelamento do evento de honorários");
        return Err(errors.into());
    }
    if reason.trim().is_empty() || reason.chars().count() > 160 {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Informe o motivo do cancelamento (até 160 caracteres).");
        return Err(errors.into());
    }
    let invoice_linked = tx
        .query("SELECT EXISTS(SELECT 1 FROM invoices WHERE firm_id=$1 AND (receivable_title_id=$2 OR expense_receivable_title_id=$2))")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    let invoice_cancel_in_progress = tx
        .query("SELECT COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if invoice_linked && !invoice_cancel_in_progress {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Título vinculado à fatura; cancele pela fatura.");
        return Err(errors.into());
    }
    let active = tx.query("SELECT EXISTS(SELECT 1 FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL)")
        .bind(firm_id).bind(title_id).scalar::<bool>().await?.unwrap_or(false);
    if active || row.1 == "cancelado" {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Só é possível cancelar títulos sem baixas ativas.");
        return Err(errors.into());
    }
    tx.query("SELECT set_config('actaz.finance_title_status','on',true)")
        .statement()
        .await?;
    tx.query(
        "UPDATE finance_titles SET status='cancelado',cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3",
    )
    .bind(encrypted_reason)
    .bind(firm_id)
    .bind(title_id)
    .update()
    .await?;
    tx.query("UPDATE collection_outbox SET status='cancelado' WHERE firm_id=$1 AND title_id=$2 AND status='pendente'")
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    tx.query("UPDATE collection_reminders SET active=false WHERE firm_id=$1 AND title_id=$2 AND active=true")
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    crate::services::case_expenses::sync_title_lifecycle_tx(tx, firm_id, title_id).await?;
    crate::services::payments::cancel_title_charges_tx(tx, firm_id, title_id).await?;
    audit_tx(
        tx,
        AuditEvent {
            firm_id,
            user_id: audit_user_id,
            action: "finance.title.cancelled",
            subject_type: "FinanceTitle",
            subject_id: Some(title_id),
            subject_key: None,
            metadata: json!({"kind":row.0}),
        },
    )
    .await
}

pub async fn undo_title_settlement(
    firm_id: i64,
    settlement_id: i64,
    created_by: i64,
    audit_user_id: i64,
    reversed_on: &str,
) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        undo_title_settlement_tx(tx, firm_id, settlement_id, created_by, audit_user_id, reversed_on).await
    })
    .await
}

pub(crate) async fn undo_title_settlement_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    settlement_id: i64,
    created_by: i64,
    audit_user_id: i64,
    reversed_on: &str,
) -> laravel::Result<i64> {
    let encrypted = crypt::encrypt_string("Estorno de baixa")?;
    let now = laravel::now().timestamp();
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let snapshot = tx
        .query(
            "SELECT s.title_id,s.entry_id,t.category_id,t.kind,e.account_id,e.amount_cents,e.direction
            FROM finance_title_settlements s JOIN finance_titles t ON t.firm_id=s.firm_id AND t.id=s.title_id
            JOIN finance_entries e ON e.firm_id=s.firm_id AND e.id=s.entry_id
            WHERE s.firm_id=$1 AND s.id=$2",
        )
        .bind(firm_id)
        .bind(settlement_id)
        .select_one_as::<(i64, i64, i64, String, i64, i64, String)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let provider_settled = tx
        .query(
            "SELECT EXISTS(
            SELECT 1 FROM finance_charge_settlements cs
            JOIN finance_title_settlements s ON s.firm_id=cs.firm_id AND s.entry_id=cs.entry_id
            WHERE s.firm_id=$1 AND s.id=$2 AND cs.kind='receipt')",
        )
        .bind(firm_id)
        .bind(settlement_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if provider_settled {
        let mut errors = InvalidInput::new();
        errors.add(
            "settlement_id",
            "Baixas recebidas por provedor devem ser tratadas pela conciliação da cobrança.",
        );
        return Err(errors.into());
    }
    let is_active_client_fund_statement_settlement = tx.query("SELECT EXISTS(
            SELECT 1 FROM client_fund_statement_fee_settlements f
            JOIN client_fund_statements s ON s.firm_id=f.firm_id AND s.id=f.statement_id
            WHERE f.firm_id=$1 AND f.settlement_id=$2
              AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id)
            UNION ALL
            SELECT 1 FROM client_fund_statement_expenses e
            JOIN client_fund_statements s ON s.firm_id=e.firm_id AND s.id=e.statement_id
            JOIN finance_title_settlements ts ON ts.firm_id=e.firm_id AND ts.entry_id=e.entry_id
            WHERE e.firm_id=$1 AND ts.id=$2
              AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id))")
            .bind(firm_id).bind(settlement_id).scalar::<bool>().await?.unwrap_or(false);
    if is_active_client_fund_statement_settlement {
        let mut errors = InvalidInput::new();
        errors.add(
            "settlement_id",
            "Estorne primeiro a prestação de contas que produziu esta baixa.",
        );
        return Err(errors.into());
    }
    tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(snapshot.2)
        .select_as::<(i64,)>()
        .await?;
    tx.query("SELECT id FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(snapshot.4)
        .select_as::<(i64,)>()
        .await?;
    tx.query("SELECT id FROM finance_entries WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(snapshot.1)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(snapshot.0)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    tx.query("SELECT id FROM finance_title_settlements WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(settlement_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    if tx
        .query("SELECT EXISTS(SELECT 1 FROM finance_entries WHERE firm_id=$1 AND reverses_entry_id=$2)")
        .bind(firm_id)
        .bind(snapshot.1)
        .scalar::<bool>()
        .await?
        .unwrap_or(false)
    {
        let mut errors = InvalidInput::new();
        errors.add("settlement_id", "Esta baixa já foi estornada.");
        return Err(errors.into());
    }
    let reverse_direction = if snapshot.6 == "entrada" { "saida" } else { "entrada" };
    tx.query("SET LOCAL actaz.finance_title_settlement_undo = 'on'")
        .statement()
        .await?;
    let reversal_id=tx.query("INSERT INTO finance_entries(firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by,reverses_entry_id,reversal_reason_encrypted)
            VALUES($1,$2,$3,$4,$5,$6::date,date_trunc('month',$6::date)::date,$7,$8,$9,$10) RETURNING id")
            .bind(firm_id).bind(snapshot.4).bind(snapshot.2).bind(snapshot.5).bind(reverse_direction).bind(reversed_on)
            .bind(&encrypted).bind(created_by).bind(snapshot.1).bind(&encrypted).insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
    tx.query("SET LOCAL actaz.finance_title_settlement_undo = 'off'")
        .statement()
        .await?;
    if let Some((contact_id, legal_case_id)) = tx
        .query("SELECT contact_id,legal_case_id FROM finance_entry_links WHERE firm_id=$1 AND entry_id=$2")
        .bind(firm_id)
        .bind(snapshot.1)
        .select_one_as::<(Option<i64>, Option<i64>)>()
        .await?
    {
        tx.query("INSERT INTO finance_entry_links(firm_id,entry_id,contact_id,legal_case_id) VALUES($1,$2,$3,$4)")
            .bind(firm_id)
            .bind(reversal_id)
            .bind(contact_id)
            .bind(legal_case_id)
            .insert()
            .await?;
    }
    tx.query("UPDATE finance_title_settlements SET reversed_by_entry_id=$1 WHERE firm_id=$2 AND id=$3")
        .bind(reversal_id)
        .bind(firm_id)
        .bind(settlement_id)
        .update()
        .await?;
    tx.query("UPDATE collection_reminders r SET active=true,status=CASE WHEN EXISTS (
                SELECT 1 FROM finance_title_links l JOIN contacts c ON c.firm_id=l.firm_id AND c.id=l.contact_id
                WHERE l.firm_id=r.firm_id AND l.title_id=r.title_id AND c.contact_type='client'
                    AND ((r.channel='email' AND c.email IS NOT NULL) OR (r.channel='whatsapp' AND c.phone IS NOT NULL))
            ) THEN 'agendada' ELSE 'sem_destinatario' END
            FROM finance_titles t WHERE r.firm_id=$1 AND r.title_id=$2 AND r.active=false
                AND r.scheduled_at > $3 AND t.firm_id=r.firm_id AND t.id=r.title_id AND t.status IN ('aberto','parcial')
                AND NOT EXISTS (SELECT 1 FROM collection_outbox o WHERE o.firm_id=r.firm_id AND o.reminder_id=r.id AND o.status='enviado')")
            .bind(firm_id).bind(snapshot.0).bind(now).update().await?;
    crate::services::case_expenses::sync_title_lifecycle_tx(tx, firm_id, snapshot.0).await?;
    crate::services::case_fees::sync_event_after_title_reversal_tx(
        tx,
        firm_id,
        snapshot.0,
        reversed_on,
        created_by,
        audit_user_id,
    )
    .await?;
    audit_tx(
        tx,
        AuditEvent {
            firm_id,
            user_id: audit_user_id,
            action: "finance.title.settlement_reversed",
            subject_type: "FinanceTitle",
            subject_id: Some(snapshot.0),
            subject_key: None,
            metadata: json!({"kind":snapshot.3,"settlement_id":settlement_id,"reversal_entry_id":reversal_id}),
        },
    )
    .await?;
    Ok(reversal_id)
}

struct AuditEvent<'a> {
    firm_id: i64,
    user_id: i64,
    action: &'a str,
    subject_type: &'a str,
    subject_id: Option<i64>,
    subject_key: Option<&'a str>,
    metadata: Value,
}

async fn audit_tx(tx: &mut AnyTransaction<'_>, event: AuditEvent<'_>) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO activity_log (firm_id, user_id, action, subject_type, subject_id, subject_key, metadata, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())",
    )
    .bind(event.firm_id)
    .bind(event.user_id)
    .bind(event.action)
    .bind(event.subject_type)
    .bind(event.subject_id)
    .bind(event.subject_key)
    .bind(event.metadata)
    .insert()
    .await?;
    Ok(())
}

fn personal_expense_error() -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(
        "category_id",
        "Despesas pessoais não podem ser lançadas nos livros da sociedade. Registre pró-labore, distribuição de lucros ou adiantamento de distribuição de lucros.",
    );
    errors.into()
}
