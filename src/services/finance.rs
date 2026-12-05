//! Finance operations for rules 8, 20 (data model), 21 and 22.
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::{Value, json};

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
    reversal_reason: Option<String>,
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
        l.contact_id, l.legal_case_id, e.reverses_entry_id, e.reversal_reason,
        e.transfer_group_id::text AS transfer_group_id
        FROM finance_entries e JOIN finance_accounts a ON a.firm_id = e.firm_id AND a.id = e.account_id
        JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
        LEFT JOIN finance_entry_links l ON l.firm_id = e.firm_id AND l.entry_id = e.id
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
                reversal_reason: row.reversal_reason,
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
    let encrypted = crypt::encrypt_string(input.description)?;
    db::transaction(async |tx| {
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
            tx.query("INSERT INTO finance_entry_links (firm_id, entry_id, contact_id, legal_case_id) VALUES ($1, $2, $3, $4)")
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
    })
    .await
}

pub async fn reverse_entry(
    firm_id: i64,
    id: i64,
    reason: &str,
    created_by: i64,
    audit_user_id: i64,
    occurred_on: &str,
) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        let snapshot = tx
            .query("SELECT account_id, category_id, transfer_group_id::text FROM finance_entries WHERE firm_id = $1 AND id = $2")
            .bind(firm_id)
            .bind(id)
            .select_one_as::<(i64, i64, Option<String>)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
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
        let encrypted_description = crypt::encrypt_string("Estorno de lançamento")?;
        let mut clicked_reversal_id = None;
        for (original_id, account_id, category_id, amount_cents, direction) in originals {
            let reverse_direction = if direction == "entrada" { "saida" } else { "entrada" };
            let reversal_id = tx
                .query(
                    "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
                     occurred_on, competence_month, description, created_by, reverses_entry_id,
                     reversal_reason, transfer_group_id)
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
                .bind(reason)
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
    })
    .await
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
pub async fn rotate_encrypted_fields() -> laravel::Result<(u64, u64)> {
    let account_count = rotate_account_numbers().await?;
    let description_count = rotate_descriptions().await?;
    Ok((account_count, description_count))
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
        Ok(count)
    })
    .await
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
