//! Finance foundation for rules 8, 20 (data model), 21 and 22 in finance-legal-rules.md.
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, FromRow};
use laravel::validation::InvalidInput;
use serde::Serialize;

#[derive(Debug, Serialize, FromRow)]
pub struct Account {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub bank_code: Option<String>,
    pub branch: Option<String>,
    pub account_number_last4: Option<String>,
    pub active: bool,
    pub opening_balance_cents: i64,
    pub opened_on: String,
    pub balance_cents: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct Category {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub nature: String,
    pub active: bool,
}

#[derive(Debug, Serialize, FromRow)]
pub struct Entry {
    pub id: i64,
    pub account_id: i64,
    pub account_name: String,
    pub category_id: i64,
    pub category_name: String,
    pub nature: String,
    pub amount_cents: i64,
    pub direction: String,
    pub occurred_on: String,
    pub competence_month: String,
    pub description: String,
    pub contact_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub reverses_entry_id: Option<i64>,
    pub reversal_reason: Option<String>,
    pub transfer_group_id: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct BookRow {
    pub category_code: String,
    pub category_name: String,
    pub direction: String,
    pub total_cents: i64,
}

pub struct NewAccount<'a> {
    pub kind: &'a str,
    pub name: &'a str,
    pub bank_code: Option<&'a str>,
    pub branch: Option<&'a str>,
    pub account_number: Option<&'a str>,
    pub opening_balance_cents: i64,
    pub opened_on: &'a str,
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
}

pub struct NewTransfer<'a> {
    pub from_account: i64,
    pub to_account: i64,
    pub amount_cents: i64,
    pub occurred_on: &'a str,
    pub competence_month: &'a str,
    pub description: &'a str,
    pub created_by: i64,
}

pub async fn accounts(firm_id: i64) -> laravel::Result<Vec<Account>> {
    db::query!(
        "SELECT a.id, a.kind, a.name, a.bank_code, a.branch, a.account_number_last4,
        a.active, a.opening_balance_cents, a.opened_on::text AS opened_on, b.balance_cents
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
    db::query!(
        "SELECT e.id, e.account_id, a.name AS account_name, e.category_id, c.name AS category_name,
        c.nature, e.amount_cents, e.direction, e.occurred_on::text AS occurred_on,
        e.competence_month::text AS competence_month, e.description, e.contact_id, e.legal_case_id,
        e.reverses_entry_id, e.reversal_reason, e.transfer_group_id::text AS transfer_group_id
        FROM finance_entries e JOIN finance_accounts a ON a.firm_id = e.firm_id AND a.id = e.account_id
        JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
        WHERE e.firm_id = {firm_id} ORDER BY e.occurred_on DESC, e.id DESC LIMIT 500"
    )
    .select_as::<Entry>()
    .await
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
    } = input;
    let encrypted = account_number.map(crypt::encrypt_string).transpose()?;
    let last4 = account_number.map(|number| {
        number
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
    });
    db::query!(
        "INSERT INTO finance_accounts (firm_id, kind, name, bank_code, branch,
        account_number_encrypted, account_number_last4, opening_balance_cents, opened_on)
        VALUES ({firm_id}, {kind}, {name}, {bank_code}, {branch}, {encrypted}, {last4},
            {opening_balance_cents}, {opened_on}::date) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

pub async fn deactivate_account(firm_id: i64, id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE finance_accounts SET active = FALSE, updated_at = now() WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    Ok(())
}

pub async fn create_category(firm_id: i64, code: &str, name: &str, nature: &str) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO finance_categories (firm_id, code, name, nature) VALUES ({firm_id}, {code}, {name}, {nature})"
    )
    .insert()
    .await?;
    Ok(())
}

pub async fn update_category(firm_id: i64, id: i64, name: &str, active: bool, nature: &str) -> laravel::Result<()> {
    if !db::query!("SELECT id FROM finance_entries WHERE firm_id = {firm_id} AND category_id = {id} LIMIT 1")
        .select_as::<(i64,)>()
        .await?
        .is_empty()
    {
        let current = db::query!("SELECT nature FROM finance_categories WHERE firm_id = {firm_id} AND id = {id}")
            .scalar::<String>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if current != nature {
            let mut errors = InvalidInput::new();
            errors.add(
                "nature",
                "A natureza não pode ser alterada após o primeiro lançamento nesta categoria.",
            );
            return Err(errors.into());
        }
    }
    db::query!(
        "UPDATE finance_categories SET name = {name}, active = {active}, nature = {nature}
        WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Creates one ledger entry. The database trigger enforces rule 8 even if a caller bypasses this service.
pub async fn create_entry(firm_id: i64, input: NewEntry<'_>) -> laravel::Result<i64> {
    let NewEntry {
        account_id,
        category_id,
        amount_cents,
        direction,
        occurred_on,
        competence_month,
        description,
        contact_id,
        legal_case_id,
        created_by,
    } = input;
    let policy = db::query!(
        "SELECT f.legal_form, c.nature, a.active AS account_active, c.active AS category_active
        FROM firms f JOIN finance_categories c ON c.firm_id = f.id AND c.id = {category_id}
        JOIN finance_accounts a ON a.firm_id = f.id AND a.id = {account_id} WHERE f.id = {firm_id}"
    )
    .select_as::<(String, String, bool, bool)>()
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| laravel::abort(404))?;
    if !policy.2 || !policy.3 {
        let mut errors = InvalidInput::new();
        errors.add("account_id", "Selecione uma conta e categoria ativos.");
        return Err(errors.into());
    }
    if policy.0 != "autonomo_pf" && policy.1 == "despesa_pessoal" {
        let mut errors = InvalidInput::new();
        errors.add("category_id", "Despesas pessoais não podem ser lançadas nos livros da sociedade. Registre pró-labore, distribuição de lucros ou adiantamento de distribuição de lucros.");
        return Err(errors.into());
    }
    db::query!(
        "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
        occurred_on, competence_month, description, contact_id, legal_case_id, created_by)
        VALUES ({firm_id}, {account_id}, {category_id}, {amount_cents}, {direction}, {occurred_on}::date,
        {competence_month}::date, {description}, {contact_id}, {legal_case_id}, {created_by}) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

pub async fn reverse_entry(
    firm_id: i64,
    id: i64,
    reason: &str,
    created_by: i64,
    occurred_on: &str,
) -> laravel::Result<i64> {
    let transfer = db::query!("SELECT transfer_group_id FROM finance_entries WHERE firm_id = {firm_id} AND id = {id}")
        .select_as::<(Option<String>,)>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(404))?
        .0;
    if let Some(original_group_id) = transfer {
        return db::transaction(async |tx| {
            tx.query("SET CONSTRAINTS finance_transfer_group_check DEFERRED")
                .statement()
                .await?;
            let originals = db::query!(
                tx,
                "SELECT id, account_id, category_id, amount_cents, direction
                FROM finance_entries WHERE firm_id = {firm_id} AND transfer_group_id::text = {original_group_id}
                ORDER BY id FOR UPDATE"
            )
            .select_as::<(i64, i64, i64, i64, String)>()
            .await?;
            if originals.len() != 2 {
                return Err(laravel::abort(500));
            }
            let already_reversed = db::query!(
                tx,
                "SELECT EXISTS (SELECT 1 FROM finance_entries e WHERE e.firm_id = {firm_id}
                    AND e.reverses_entry_id IN (SELECT id FROM finance_entries
                        WHERE firm_id = {firm_id} AND transfer_group_id::text = {original_group_id}))"
            )
            .select_as::<(bool,)>()
            .await?
            .remove(0)
            .0;
            if already_reversed {
                let mut errors = InvalidInput::new();
                errors.add("reason", "Esta transferência já foi estornada.");
                return Err(errors.into());
            }
            let reversal_group_id = db::query!(tx, "SELECT gen_random_uuid()::text AS id")
                .select_as::<(String,)>()
                .await?
                .remove(0)
                .0;
            let mut clicked_reversal_id = None;
            for (original_id, account_id, category_id, amount_cents, direction) in originals {
                let reversal_direction = if direction == "entrada" { "saida" } else { "entrada" };
                let reversal_id = db::query!(
                    tx,
                    "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
                    occurred_on, competence_month, description, created_by, reverses_entry_id,
                    reversal_reason, transfer_group_id)
                    VALUES ({firm_id}, {account_id}, {category_id}, {amount_cents}, {reversal_direction},
                    {occurred_on}::date, date_trunc('month', {occurred_on}::date)::date,
                    'Estorno de transferência', {created_by}, {original_id}, {reason}, {reversal_group_id}::uuid)
                    RETURNING id"
                )
                .insert_returning_id()
                .await?
                .ok_or_else(|| laravel::abort(500))?;
                if original_id == id {
                    clicked_reversal_id = Some(reversal_id);
                }
            }
            tx.query("SET CONSTRAINTS finance_transfer_group_check IMMEDIATE")
                .statement()
                .await?;
            clicked_reversal_id.ok_or_else(|| laravel::abort(500))
        })
        .await;
    }
    let already_reversed =
        !db::query!("SELECT id FROM finance_entries WHERE firm_id = {firm_id} AND reverses_entry_id = {id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty();
    if already_reversed {
        let mut errors = InvalidInput::new();
        errors.add("reason", "Este lançamento já foi estornado.");
        return Err(errors.into());
    }
    db::query!(
        "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
        occurred_on, competence_month, description, created_by, reverses_entry_id, reversal_reason)
        SELECT firm_id, account_id, category_id, amount_cents,
            CASE direction WHEN 'entrada' THEN 'saida' ELSE 'entrada' END,
            {occurred_on}::date, date_trunc('month', {occurred_on}::date)::date,
            'Estorno de lançamento', {created_by}, id, {reason}
        FROM finance_entries WHERE firm_id = {firm_id} AND id = {id} RETURNING id"
    )
    .insert_returning_id()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

/// A transfer is a balanced, two-row operation and both sides commit or neither does.
pub async fn transfer(firm_id: i64, input: NewTransfer<'_>) -> laravel::Result<()> {
    let NewTransfer {
        from_account,
        to_account,
        amount_cents,
        occurred_on,
        competence_month,
        description,
        created_by,
    } = input;
    if amount_cents <= 0 || from_account == to_account {
        let mut errors = InvalidInput::new();
        errors.add("amount_cents", "Use contas diferentes e informe um valor positivo.");
        return Err(errors.into());
    }
    db::transaction(async |tx| {
        let group_id = db::query!(tx, "SELECT gen_random_uuid()::text AS id")
            .select_as::<(String,)>()
            .await?
            .remove(0)
            .0;
        let category_id = db::query!(
            tx,
            "SELECT id FROM finance_categories WHERE firm_id = {firm_id} AND code = 'transferencia_contas'"
        )
        .select_as::<(i64,)>()
        .await?
        .first()
        .map(|row| row.0)
        .ok_or_else(|| laravel::abort(404))?;
        for (account_id, direction) in [(from_account, "saida"), (to_account, "entrada")] {
            db::query!(
                tx,
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
                occurred_on, competence_month, description, created_by, transfer_group_id)
                VALUES ({firm_id}, {account_id}, {category_id}, {amount_cents}, {direction}, {occurred_on}::date,
                    {competence_month}::date, {description}, {created_by}, {group_id}::uuid)"
            )
            .insert()
            .await?;
        }
        tx.query("SET CONSTRAINTS finance_transfer_group_check IMMEDIATE")
            .statement()
            .await?;
        Ok(())
    })
    .await
}

pub async fn book(firm_id: i64, from: &str, until: &str) -> laravel::Result<Vec<BookRow>> {
    db::query!(
        "SELECT c.code AS category_code, c.name AS category_name, e.direction,
        SUM(e.amount_cents)::bigint AS total_cents
        FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
        WHERE e.firm_id = {firm_id} AND e.occurred_on >= ({from} || '-01')::date
          AND e.occurred_on < (({until} || '-01')::date + INTERVAL '1 month')
          AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal')
        GROUP BY c.code, c.name, e.direction ORDER BY c.name, e.direction"
    )
    .select_as::<BookRow>()
    .await
}

/// Re-wrap encrypted account numbers as part of `sealed:rotate-keys` (rule 20 data model).
pub async fn rotate_account_numbers() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let rows = tx
            .query(
                "SELECT id, firm_id, account_number_encrypted FROM finance_accounts
            WHERE account_number_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
            )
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
