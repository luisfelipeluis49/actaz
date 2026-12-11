use laravel::crypt::{self};
use laravel::db::{self, Transaction};
use laravel::validation::InvalidInput;
use serde_json::json;

use super::*;

/// Creates an append-only ledger row. Rule 8 separation and same-firm links are checked before commit.
pub async fn create_entry(firm_id: i64, input: NewEntry<'_>) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        ensure_manual_entry_category_allowed(tx, firm_id, input.category_id).await?;
        create_entry_tx(tx, firm_id, input).await
    })
    .await
}

pub(crate) async fn ensure_manual_entry_category_allowed(
    tx: &mut Transaction<'_>,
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
    tx: &mut Transaction<'_>,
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
    tx: &mut Transaction<'_>,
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
    tx: &mut Transaction<'_>,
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
