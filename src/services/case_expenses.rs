//! Case expenses and reimbursement operations for finance legal rules 9, 10, 17 and 22.
use laravel::crypt::{self, Cipher, Encrypted, Encrypter};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::http::UploadedFile;
use laravel::storage;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use crate::services::finance;

const RECEIPT_MAX_BYTES: usize = 10 * 1024 * 1024;
const RECEIPT_CIPHERTEXT_LIMIT: u64 = 30 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct Expense {
    pub id: i64,
    pub legal_case_id: Option<i64>,
    pub case_reference: String,
    pub contact_id: Option<i64>,
    pub contact_name: Option<String>,
    pub incurred_on: String,
    pub amount_cents: String,
    pub opponent_reimbursed_cents: String,
    pub category_id: i64,
    pub category_name: String,
    pub description: String,
    pub supplier: Option<String>,
    pub reimbursable: bool,
    pub funding_state: String,
    pub status: String,
    pub paid_on: Option<String>,
    pub receipt_count: i64,
    pub reimbursement_title_id: Option<i64>,
    pub receipts: Vec<Receipt>,
}

#[derive(Debug, Serialize)]
pub struct Receipt {
    pub id: i64,
    pub original_name: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub mime_type: String,
}

#[derive(Debug, Serialize)]
pub struct ExpensePage {
    pub items: Vec<Expense>,
    pub page: u32,
    pub per_page: u32,
    pub total: i64,
    pub total_cents: String,
}

#[derive(FromRow)]
struct StoredExpense {
    id: i64,
    legal_case_id: i64,
    case_reference: String,
    contact_id: Option<i64>,
    contact_name: Option<String>,
    incurred_on: String,
    amount_cents: i64,
    opponent_reimbursed_cents: i64,
    category_id: i64,
    category_name: String,
    description: Encrypted<String>,
    supplier: Option<Encrypted<String>>,
    reimbursable: bool,
    funding_state: String,
    status: String,
    paid_on: Option<String>,
    receipt_count: i64,
    reimbursement_title_id: Option<i64>,
}

#[derive(FromRow)]
struct StoredReceipt {
    id: i64,
    original_name: Encrypted<String>,
    sha256: String,
    size_bytes: i64,
    mime_type: String,
    storage_key: String,
    data_key_encrypted: Encrypted<String>,
}

pub struct NewExpense<'a> {
    pub legal_case_id: i64,
    pub incurred_on: &'a str,
    pub amount_cents: i64,
    pub category_id: i64,
    pub description: &'a str,
    pub supplier: Option<&'a str>,
    pub reimbursable: bool,
    pub funding_state: &'a str,
    pub paid_on: Option<&'a str>,
    pub payment_account_id: Option<i64>,
    pub created_by: i64,
    pub audit_user_id: i64,
}

pub async fn list(
    firm_id: i64,
    user_id: i64,
    case_id: Option<i64>,
    contact_id: Option<i64>,
    status: Option<&str>,
    funding_state: Option<&str>,
    page: u32,
) -> laravel::Result<ExpensePage> {
    let page = page.max(1);
    let offset = i64::from(page.saturating_sub(1)) * 100;
    let totals = db::query!(
        "WITH visible_cases AS (
            SELECT lc.* FROM legal_cases lc
            WHERE lc.firm_id={firm_id}
              AND EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                          JOIN permissions p ON p.id=pp.permission_id
                          WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.view')
              AND (NOT lc.is_sealed
                   OR EXISTS (SELECT 1 FROM case_members cm WHERE cm.firm_id=lc.firm_id AND cm.legal_case_id=lc.id AND cm.user_id={user_id})
                   OR EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                              JOIN permissions p ON p.id=pp.permission_id
                              WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.all.view')
                   OR (NOT lc.strict_seal AND EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                              JOIN permissions p ON p.id=pp.permission_id
                              WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.sealed.manage')))
         )
         SELECT count(*)::bigint,COALESCE(sum(e.amount_cents),0)::bigint
         FROM case_expenses e JOIN visible_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         WHERE e.firm_id={firm_id} AND ({case_id}::bigint IS NULL OR e.legal_case_id={case_id}::bigint)
           AND ({contact_id}::bigint IS NULL OR lc.contact_id={contact_id}::bigint)
           AND ({status}::text IS NULL OR e.status={status}::text)
           AND ({funding_state}::text IS NULL OR e.funding_state={funding_state}::text)"
    )
    .select_one_as::<(i64, i64)>()
    .await?
    .unwrap_or((0, 0));
    let rows = db::query!(
        "WITH visible_cases AS (
            SELECT lc.* FROM legal_cases lc
            WHERE lc.firm_id={firm_id}
              AND EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                          JOIN permissions p ON p.id=pp.permission_id
                          WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.view')
              AND (NOT lc.is_sealed
                   OR EXISTS (SELECT 1 FROM case_members cm WHERE cm.firm_id=lc.firm_id AND cm.legal_case_id=lc.id AND cm.user_id={user_id})
                   OR EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                              JOIN permissions p ON p.id=pp.permission_id
                              WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.all.view')
                   OR (NOT lc.strict_seal AND EXISTS (SELECT 1 FROM firm_user fu JOIN profile_permission pp ON pp.profile_id=fu.profile_id
                              JOIN permissions p ON p.id=pp.permission_id
                              WHERE fu.firm_id=lc.firm_id AND fu.user_id={user_id} AND fu.active AND p.key='law.cases.sealed.manage')))
         )
         SELECT e.id,e.legal_case_id,
            CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number, lc.title) END AS case_reference,
            lc.contact_id,c.name AS contact_name,e.incurred_on::text AS incurred_on,e.amount_cents,
            (SELECT COALESCE(sum(
                CASE WHEN op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id) THEN op.firm_cents ELSE 0 END
            ),0)::bigint FROM case_expense_opponent_reimbursements op WHERE op.firm_id=e.firm_id AND op.expense_id=e.id) AS opponent_reimbursed_cents,
            e.category_id,fc.name AS category_name,e.description_encrypted AS description,e.supplier_encrypted AS supplier,
            e.reimbursable,e.funding_state,e.status,e.paid_on::text AS paid_on,
            (SELECT count(*) FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)::bigint AS receipt_count,
            l.title_id AS reimbursement_title_id
         FROM case_expenses e JOIN visible_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
         WHERE e.firm_id={firm_id} AND ({case_id}::bigint IS NULL OR e.legal_case_id={case_id}::bigint)
           AND ({contact_id}::bigint IS NULL OR lc.contact_id={contact_id}::bigint)
           AND ({status}::text IS NULL OR e.status={status}::text)
           AND ({funding_state}::text IS NULL OR e.funding_state={funding_state}::text)
         ORDER BY e.incurred_on DESC,e.id DESC LIMIT 100 OFFSET {offset}"
    )
    .select_as::<StoredExpense>()
    .await?;
    Ok(ExpensePage {
        items: rows
            .into_iter()
            .map(expense_from_row)
            .collect::<laravel::Result<Vec<_>>>()?,
        page,
        per_page: 100,
        total: totals.0,
        total_cents: totals.1.to_string(),
    })
}

pub async fn one(firm_id: i64, expense_id: i64) -> laravel::Result<Expense> {
    let row = db::query!(
        "SELECT e.id,e.legal_case_id,COALESCE(lc.case_number,lc.title) AS case_reference,lc.contact_id,c.name AS contact_name,
            e.incurred_on::text AS incurred_on,e.amount_cents,
            (SELECT COALESCE(sum(
                CASE WHEN op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id) THEN op.firm_cents ELSE 0 END
            ),0)::bigint FROM case_expense_opponent_reimbursements op WHERE op.firm_id=e.firm_id AND op.expense_id=e.id) AS opponent_reimbursed_cents,
            e.category_id,fc.name AS category_name,e.description_encrypted AS description,e.supplier_encrypted AS supplier,
            e.reimbursable,e.funding_state,e.status,e.paid_on::text AS paid_on,
            (SELECT count(*) FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)::bigint AS receipt_count,
            l.title_id AS reimbursement_title_id
         FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
         WHERE e.firm_id={firm_id} AND e.id={expense_id}"
    )
    .select_one_as::<StoredExpense>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    expense_from_row(row)
}

pub async fn has_active_payment_entry(firm_id: i64, expense_id: i64) -> laravel::Result<bool> {
    Ok(db::query!(
        "SELECT EXISTS(
        SELECT 1 FROM case_expense_payment_links p
        JOIN finance_entries e ON e.firm_id=p.firm_id AND e.id=p.entry_id
        WHERE p.firm_id={firm_id} AND p.expense_id={expense_id}
          AND NOT EXISTS(SELECT 1 FROM finance_entries r WHERE r.firm_id=e.firm_id AND r.reverses_entry_id=e.id)
    )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false))
}

pub async fn create(firm_id: i64, input: NewExpense<'_>) -> laravel::Result<i64> {
    validate_expense(&input)?;
    let description = crypt::encrypt_string(input.description.trim())?;
    let supplier = input.supplier.map(str::trim).map(crypt::encrypt_string).transpose()?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        require_expense_category(tx, firm_id, input.category_id).await?;
        let contact_id = case_contact(tx, firm_id, input.legal_case_id).await?;
        let competence_month = format!("{}-01", &input.incurred_on[..7]);
        let active_account = if let Some(account_id) = input.payment_account_id {
            tx.query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id)
                .bind(account_id)
                .scalar::<bool>()
                .await?
                .ok_or_else(|| laravel::abort(404))?
        } else {
            false
        };
        if input.payment_account_id.is_some() && !active_account {
            return Err(field_error("payment_account_id", "Selecione uma conta ativa."));
        }
        let id = tx
            .query("INSERT INTO case_expenses (firm_id,legal_case_id,incurred_on,amount_cents,category_id,description_encrypted,supplier_encrypted,reimbursable,funding_state,paid_on,created_by) VALUES ($1,$2,$3::date,$4,$5,$6,$7,$8,$9,$10::date,$11) RETURNING id")
            .bind(firm_id).bind(input.legal_case_id).bind(input.incurred_on).bind(input.amount_cents)
            .bind(input.category_id).bind(description).bind(supplier).bind(input.reimbursable)
            .bind(input.funding_state).bind(input.paid_on).bind(input.created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        audit(tx, firm_id, input.audit_user_id, "finance.expense.created", "CaseExpense", id,
            json!({"kind":"expense"})).await?;
        if let Some(account_id) = input.payment_account_id {
            let entry_id = finance::create_entry_tx(
                tx,
                firm_id,
                finance::NewEntry {
                    account_id,
                    category_id: input.category_id,
                    amount_cents: input.amount_cents,
                    direction: "saida",
                    occurred_on: input.paid_on.unwrap_or(input.incurred_on),
                    competence_month: &competence_month,
                    description: "Despesa processual",
                    contact_id,
                    legal_case_id: Some(input.legal_case_id),
                    created_by: input.created_by,
                    audit_user_id: input.audit_user_id,
                },
            )
            .await?;
            tx.query("INSERT INTO case_expense_payment_links (firm_id,expense_id,entry_id) VALUES ($1,$2,$3)")
                .bind(firm_id).bind(id).bind(entry_id).insert().await?;
        }
        Ok(id)
    }).await
}

pub async fn update(firm_id: i64, expense_id: i64, input: NewExpense<'_>) -> laravel::Result<()> {
    validate_expense(&input)?;
    let description = crypt::encrypt_string(input.description.trim())?;
    let supplier = input.supplier.map(str::trim).map(crypt::encrypt_string).transpose()?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let expense = tx.query("SELECT status,invoice_id FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(expense_id).select_one_as::<(String,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
        if expense.0 != "registrada" { return Err(field_error("expense", "Só é possível editar despesas registradas.")); }
        if expense.1.is_some() { return Err(field_error("expense", "A despesa está reservada em uma fatura.")); }
        let current_payment = active_payment_entry(tx, firm_id, expense_id).await?;
        if current_payment.is_some() && !user_can_manage_tx(tx, firm_id, input.audit_user_id).await? {
            return Err(laravel::abort(403));
        }
        let mut category_ids = vec![input.category_id];
        if let Some(payment) = &current_payment { category_ids.push(payment.2); }
        category_ids.sort_unstable();
        category_ids.dedup();
        for category_id in category_ids {
            let category = tx.query("SELECT nature,active FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id).bind(category_id).select_one_as::<(String,bool)>().await?.ok_or_else(|| laravel::abort(404))?;
            if category_id == input.category_id && (category.0 != "despesa" || !category.1) {
                return Err(field_error("category_id", "Selecione uma categoria ativa de despesa."));
            }
        }
        let mut account_ids = current_payment.as_ref().map(|payment| vec![payment.1]).unwrap_or_default();
        account_ids.extend(input.payment_account_id);
        account_ids.sort_unstable();
        account_ids.dedup();
        for account_id in account_ids {
            let active = tx.query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id).bind(account_id).scalar::<bool>().await?.ok_or_else(|| laravel::abort(404))?;
            if input.payment_account_id == Some(account_id) && !active {
                return Err(field_error("payment_account_id", "Selecione uma conta ativa."));
            }
        }
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(input.legal_case_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let contact_id = case_contact(tx, firm_id, input.legal_case_id).await?;
        let occurred_on = input.paid_on.unwrap_or(input.incurred_on);
        let keep_payment = input.funding_state != "paga_pelo_cliente";
        if let Some(payment) = current_payment {
            let target_account_id = input.payment_account_id.unwrap_or(payment.1);
            let new_competence = format!("{}-01", &input.incurred_on[..7]);
            let needs_replacement = !keep_payment
                || input.amount_cents != payment.3
                || input.category_id != payment.2
                || occurred_on != payment.4
                || new_competence != payment.5
                || contact_id != payment.6
                || Some(input.legal_case_id) != payment.7
                || target_account_id != payment.1;
            if needs_replacement {
                let corrected_on = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
                finance::reverse_entry_tx(
                    tx,
                    firm_id,
                    payment.0,
                    "Correção de despesa processual",
                    input.created_by,
                    input.audit_user_id,
                    &corrected_on,
                )
                .await?;
                if keep_payment {
                    let entry_id = finance::create_entry_tx(
                        tx,
                        firm_id,
                        finance::NewEntry {
                            account_id: target_account_id,
                            category_id: input.category_id,
                            amount_cents: input.amount_cents,
                            direction: "saida",
                            occurred_on,
                            competence_month: &new_competence,
                            description: "Despesa processual",
                            contact_id,
                            legal_case_id: Some(input.legal_case_id),
                            created_by: input.created_by,
                            audit_user_id: input.audit_user_id,
                        },
                    )
                    .await?;
                    tx.query("INSERT INTO case_expense_payment_links (firm_id,expense_id,entry_id) VALUES ($1,$2,$3)")
                        .bind(firm_id).bind(expense_id).bind(entry_id).insert().await?;
                }
            }
        } else if keep_payment && let Some(account_id) = input.payment_account_id {
            let entry_id = finance::create_entry_tx(
                tx,
                firm_id,
                finance::NewEntry {
                    account_id,
                    category_id: input.category_id,
                    amount_cents: input.amount_cents,
                    direction: "saida",
                    occurred_on,
                    competence_month: &format!("{}-01", &input.incurred_on[..7]),
                    description: "Despesa processual",
                    contact_id,
                    legal_case_id: Some(input.legal_case_id),
                    created_by: input.created_by,
                    audit_user_id: input.audit_user_id,
                },
            )
            .await?;
            tx.query("INSERT INTO case_expense_payment_links (firm_id,expense_id,entry_id) VALUES ($1,$2,$3)")
                .bind(firm_id).bind(expense_id).bind(entry_id).insert().await?;
        }
        tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
        tx.query("UPDATE case_expenses SET legal_case_id=$1,incurred_on=$2::date,amount_cents=$3,category_id=$4,description_encrypted=$5,supplier_encrypted=$6,reimbursable=$7,funding_state=$8,paid_on=$9::date,updated_at=now() WHERE firm_id=$10 AND id=$11")
            .bind(input.legal_case_id).bind(input.incurred_on).bind(input.amount_cents).bind(input.category_id)
            .bind(description).bind(supplier).bind(input.reimbursable).bind(input.funding_state).bind(input.paid_on)
            .bind(firm_id).bind(expense_id).update().await?;
        tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        audit(tx, firm_id, input.audit_user_id, "finance.expense.updated", "CaseExpense", expense_id,
            json!({"kind":"expense"})).await?;
        Ok(())
    }).await
}

pub async fn cancel(
    firm_id: i64,
    expense_id: i64,
    reason: &str,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    if reason.trim().is_empty() || reason.chars().count() > 160 {
        return Err(field_error(
            "reason",
            "Informe o motivo do cancelamento (até 160 caracteres).",
        ));
    }
    let encrypted_reason = crypt::encrypt_string(reason.trim())?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let expense = tx.query("SELECT id,invoice_id FROM case_expenses WHERE firm_id=$1 AND id=$2 AND status='registrada' FOR UPDATE")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
        if expense.1.is_some() { return Err(field_error("expense", "A despesa está reservada em uma fatura.")); }
        let payment = active_payment_entry(tx, firm_id, expense_id).await?;
        if payment.is_some() && !user_can_manage_tx(tx, firm_id, audit_user_id).await? {
            return Err(laravel::abort(403));
        }
        if let Some(payment) = &payment {
            tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id).bind(payment.2).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
            tx.query("SELECT id FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id).bind(payment.1).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        }
        if let Some(payment) = payment {
            let reversed_on = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
            finance::reverse_entry_tx_with_text(
                tx,
                firm_id,
                payment.0,
                finance::ReverseEntryText {
                    reason: "Estorno de despesa",
                    description: "Estorno de despesa",
                },
                created_by,
                audit_user_id,
                &reversed_on,
            )
            .await?;
        }
        tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
        tx.query("UPDATE case_expenses SET status='cancelada',cancellation_reason_encrypted=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
            .bind(encrypted_reason).bind(firm_id).bind(expense_id).update().await?;
        tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        audit(tx, firm_id, audit_user_id, "finance.expense.cancelled", "CaseExpense", expense_id,
            json!({"kind":"expense"})).await?;
        Ok(())
    }).await
}

pub async fn receipts(firm_id: i64, expense_id: i64) -> laravel::Result<Vec<Receipt>> {
    let rows = db::query!("SELECT id,original_name_encrypted AS original_name,sha256,size_bytes,mime_type,storage_key,data_key_encrypted FROM case_expense_receipts WHERE firm_id={firm_id} AND expense_id={expense_id} ORDER BY id")
        .select_as::<StoredReceipt>().await?;
    rows.into_iter()
        .map(|row| {
            Ok(Receipt {
                id: row.id,
                original_name: row.original_name.as_str().to_owned(),
                sha256: row.sha256,
                size_bytes: row.size_bytes,
                mime_type: row.mime_type,
            })
        })
        .collect()
}

pub async fn store_receipt(
    firm_id: i64,
    expense_id: i64,
    file: &UploadedFile,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    let bytes = file.bytes().await?;
    let mime =
        receipt_mime(&bytes).ok_or_else(|| field_error("receipt", "Envie um arquivo PDF, JPEG ou PNG válido."))?;
    if !receipt_size_valid(bytes.len()) {
        return Err(field_error("receipt", "O comprovante deve ter até 10 MB."));
    }
    let checksum = hex::encode(Sha256::digest(&bytes));
    let name = clean_filename(file.client_name());
    let encrypted_name = crypt::encrypt_string(&name)?;
    let data_key = Encrypter::generate_key(Cipher::Aes256Gcm);
    let data_encrypter = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?;
    let encrypted_bytes = data_encrypter.encrypt(hex::encode(&bytes))?.into_bytes();
    let encrypted_data_key = crypt::encrypt_string(&data_key)?;
    let random = db::query!("SELECT gen_random_uuid()::text AS key")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    let key = format!("case-expenses/{firm_id}/{expense_id}/{random}.enc");
    // TODO(#59): migrate receipt objects and metadata into the Vault when it lands.
    let disk = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?;
    disk.put(&key, encrypted_bytes).await?;
    let result = db::transaction(async |tx| {
        let status = tx.query("SELECT status FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(expense_id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        if status != "registrada" { return Err(field_error("receipt", "Só é possível anexar comprovantes a despesas registradas.")); }
        let id = tx.query("INSERT INTO case_expense_receipts (firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted) VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id")
            .bind(firm_id).bind(expense_id).bind(&key).bind(checksum).bind(bytes.len() as i64).bind(mime).bind(encrypted_name).bind(encrypted_data_key)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        audit(tx, firm_id, audit_user_id, "finance.expense.receipt_added", "CaseExpenseReceipt", id,
            json!({"kind":"receipt","expense_id":expense_id})).await?;
        Ok(id)
    }).await;
    if result.is_err() && disk.delete(&key).await.is_err() {
        let _ = db::query!("INSERT INTO case_expense_receipt_deletion_outbox(firm_id,storage_key) VALUES ({firm_id},{key}) ON CONFLICT (firm_id,storage_key) DO NOTHING")
            .insert().await;
    }
    result
}

pub async fn download_receipt(firm_id: i64, receipt_id: i64) -> laravel::Result<(Vec<u8>, String, String)> {
    let row = db::query!("SELECT id,original_name_encrypted AS original_name,sha256,size_bytes,mime_type,storage_key,data_key_encrypted FROM case_expense_receipts WHERE firm_id={firm_id} AND id={receipt_id}")
        .select_one_as::<StoredReceipt>().await?.ok_or_else(|| laravel::abort(404))?;
    let disk = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?;
    let contents = disk.get_with_limit(&row.storage_key, RECEIPT_CIPHERTEXT_LIMIT).await?;
    let data_key = row.data_key_encrypted.as_str().to_owned();
    let data_encrypter = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?;
    let encoded_bytes: String =
        data_encrypter.decrypt(std::str::from_utf8(&contents).map_err(|_| laravel::abort(500))?)?;
    let bytes = hex::decode(encoded_bytes).map_err(|_| laravel::abort(500))?;
    if bytes.len() as i64 != row.size_bytes || hex::encode(Sha256::digest(&bytes)) != row.sha256 {
        return Err(laravel::abort(500));
    }
    Ok((bytes, row.mime_type, row.original_name.as_str().to_owned()))
}

/// Removes a receipt in the correction window or after retention, unless a tax proceeding is open.
pub async fn delete_receipt(firm_id: i64, receipt_id: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query("SELECT e.id FROM case_expenses e JOIN case_expense_receipts r ON r.firm_id=e.firm_id AND r.expense_id=e.id WHERE e.firm_id=$1 AND r.id=$2 FOR UPDATE OF e")
            .bind(firm_id).bind(receipt_id).scalar::<i64>().await?
            .ok_or_else(|| laravel::abort(404))?;
        let row = tx.query("SELECT r.storage_key,r.expense_id,
            (NOT f.finance_tax_proceeding_open AND (
              (e.status='registrada' AND e.paid_on IS NULL
               AND (r.created_at AT TIME ZONE 'America/Sao_Paulo') > (now() AT TIME ZONE 'America/Sao_Paulo')-interval '24 hours'
               AND NOT EXISTS(SELECT 1 FROM case_expense_payment_links p WHERE p.firm_id=r.firm_id AND p.expense_id=r.expense_id)
               AND NOT EXISTS(SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=r.firm_id AND l.expense_id=r.expense_id)
               AND NOT EXISTS(SELECT 1 FROM case_expense_opponent_reimbursements o WHERE o.firm_id=r.firm_id AND o.expense_id=r.expense_id)
               AND NOT EXISTS(SELECT 1 FROM case_expense_settlement_allocations a WHERE a.firm_id=r.firm_id AND a.expense_id=r.expense_id))
              OR (now() AT TIME ZONE 'America/Sao_Paulo')::date >
                 (make_date(EXTRACT(YEAR FROM (r.created_at AT TIME ZONE 'America/Sao_Paulo'))::int+6,1,1)-1)
            )) AS can_delete
            FROM case_expense_receipts r JOIN case_expenses e ON e.firm_id=r.firm_id AND e.id=r.expense_id
            JOIN firms f ON f.id=r.firm_id WHERE r.firm_id=$1 AND r.id=$2 FOR UPDATE OF r,e")
            .bind(firm_id).bind(receipt_id).select_one_as::<(String,i64,bool)>().await?
            .ok_or_else(||laravel::abort(404))?;
        if !row.2 { return Err(laravel::abort(422)); }
        tx.query("INSERT INTO case_expense_receipt_deletion_outbox(firm_id,storage_key) VALUES($1,$2) ON CONFLICT (firm_id,storage_key) DO NOTHING")
            .bind(firm_id).bind(&row.0).insert().await?;
        tx.query("DELETE FROM case_expense_receipts WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(receipt_id).delete().await?;
        audit(tx,firm_id,audit_user_id,"finance.expense.receipt_deleted","CaseExpenseReceipt",receipt_id,
            json!({"kind":"receipt","expense_id":row.1})).await?;
        Ok(())
    }).await?;
    let _ = retry_receipt_storage_deletions().await;
    Ok(())
}

pub async fn retry_receipt_storage_deletions() -> laravel::Result<u64> {
    let claimed = db::transaction(async |tx| {
        tx.query(
            "WITH pending AS (
            SELECT id FROM case_expense_receipt_deletion_outbox
            WHERE available_at <= now() AND (locked_until IS NULL OR locked_until < now())
            ORDER BY id FOR UPDATE SKIP LOCKED LIMIT 50
         ) UPDATE case_expense_receipt_deletion_outbox d SET locked_until=now()+interval '5 minutes'
           FROM pending p WHERE d.id=p.id RETURNING d.id,d.firm_id,d.storage_key",
        )
        .select_as::<(i64, i64, String)>()
        .await
    })
    .await?;
    let disk = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?;
    let mut deleted = 0;
    for (id, firm_id, key) in claimed {
        if disk.delete(&key).await.is_ok() {
            db::query!("DELETE FROM case_expense_receipt_deletion_outbox WHERE firm_id={firm_id} AND id={id}")
                .delete()
                .await?;
            deleted += 1;
        } else {
            db::query!("UPDATE case_expense_receipt_deletion_outbox SET attempts=attempts+1,available_at=now()+LEAST(interval '1 day',interval '1 minute' * power(2,LEAST(attempts,10))),locked_until=NULL WHERE firm_id={firm_id} AND id={id}").update().await?;
        }
    }
    Ok(deleted)
}

pub async fn rotate_encrypted_fields() -> laravel::Result<(u64, u64)> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.case_expense_key_rotation='on'").statement().await?;
        let expenses = tx.query("SELECT id,firm_id,description_encrypted,supplier_encrypted,cancellation_reason_encrypted FROM case_expenses ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>,Option<Encrypted<String>>,Option<Encrypted<String>>)>().await?;
        let mut expense_count = 0;
        for (id,firm_id,description,supplier,cancellation_reason) in expenses {
            let description = description.uses_previous_key().then(|| crypt::encrypt_string(description.as_str())).transpose()?;
            let supplier = supplier.filter(|value| value.uses_previous_key()).map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            let cancellation_reason = cancellation_reason.filter(|value| value.uses_previous_key())
                .map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            if description.is_some() || supplier.is_some() || cancellation_reason.is_some() {
                tx.query("UPDATE case_expenses SET description_encrypted=COALESCE($1,description_encrypted),supplier_encrypted=COALESCE($2,supplier_encrypted),cancellation_reason_encrypted=COALESCE($3,cancellation_reason_encrypted) WHERE firm_id=$4 AND id=$5")
                    .bind(description).bind(supplier).bind(cancellation_reason).bind(firm_id).bind(id).update().await?;
                expense_count += 1;
            }
        }
        let receipts = tx.query("SELECT id,firm_id,original_name_encrypted,data_key_encrypted FROM case_expense_receipts ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>,Encrypted<String>)>().await?;
        let mut receipt_count = 0;
        for (id,firm_id,name,data_key) in receipts {
            let name = name.uses_previous_key().then(|| crypt::encrypt_string(name.as_str())).transpose()?;
            let data_key = data_key.uses_previous_key().then(|| crypt::encrypt_string(data_key.as_str())).transpose()?;
            if name.is_some() || data_key.is_some() {
                tx.query("UPDATE case_expense_receipts SET original_name_encrypted=COALESCE($1,original_name_encrypted),data_key_encrypted=COALESCE($2,data_key_encrypted) WHERE firm_id=$3 AND id=$4")
                    .bind(name).bind(data_key).bind(firm_id).bind(id).update().await?;
                receipt_count += 1;
            }
        }
        Ok((expense_count,receipt_count))
    }).await
}

pub async fn request_reimbursement(
    firm_id: i64,
    expense_ids: &[i64],
    due_on: &str,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    // TODO(#48): apply IPCA from each expense's paid_on date and legal interest only from this due date.
    if expense_ids.is_empty() || expense_ids.len() > 250 {
        return Err(field_error("expense_ids", "Selecione despesas para reembolso."));
    }
    let due = due_on
        .parse::<laravel::time::civil::Date>()
        .map_err(|_| field_error("due_on", "Informe um vencimento válido."))?;
    let mut ids = expense_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let category_id = tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='reembolso_despesas' AND nature='receita' AND active FOR SHARE")
            .bind(firm_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let mut selected = Vec::new();
        for expense_id in &ids {
            let row = tx.query("SELECT e.amount_cents,e.funding_state,e.status,e.reimbursable,e.incurred_on::text,lc.contact_id,e.invoice_id FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id WHERE e.firm_id=$1 AND e.id=$2 FOR UPDATE OF e")
                .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,bool,String,Option<i64>,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
            let already_received = tx.query("SELECT COALESCE(sum(op.firm_cents) FILTER (WHERE op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)),0)::bigint FROM case_expense_opponent_reimbursements op WHERE op.firm_id=$1 AND op.expense_id=$2")
                .bind(firm_id).bind(expense_id).scalar::<i64>().await?.unwrap_or(0);
            let receipt = tx.query("SELECT EXISTS(SELECT 1 FROM case_expense_receipts WHERE firm_id=$1 AND expense_id=$2)").bind(firm_id).bind(expense_id).scalar::<bool>().await?.unwrap_or(false);
            let active_title = tx.query("SELECT EXISTS(SELECT 1 FROM case_expense_title_links WHERE firm_id=$1 AND expense_id=$2 AND active)")
                .bind(firm_id).bind(expense_id).scalar::<bool>().await?.unwrap_or(false);
            selected.push((*expense_id,row.0.saturating_sub(already_received),row.1,row.2,row.3,row.4,row.5,receipt,active_title,row.6));
        }
        let eligible = selected.iter().all(|row| row.2 == "adiantada_escritorio_pendente" && row.3 == "registrada" && row.4 && row.1 > 0 && !row.8 && row.9.is_none());
        if !eligible { return Err(field_error("expense_ids", "Selecione despesas adiantadas pelo escritório ainda não reembolsadas.")); }
        let missing = selected.iter().filter(|row| !row.7).map(|row| row.0.to_string()).collect::<Vec<_>>();
        if !missing.is_empty() { return Err(field_error("missing_receipts", &format!("Inclua ao menos um comprovante nas despesas: {}.", missing.join(", ")))); }
        let contact_id = selected[0].6.ok_or_else(|| field_error("expense_ids", "As despesas precisam estar vinculadas a um cliente."))?;
        let same_client = selected.iter().all(|row| row.6 == Some(contact_id));
        if !same_client { return Err(field_error("expense_ids", "Selecione despesas de um único cliente.")); }
        let client_type = tx.query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(contact_id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        if client_type != "client" { return Err(field_error("expense_ids", "O reembolso exige despesas de um cliente.")); }
        let amount = selected.iter().try_fold(0_i64, |sum,row| sum.checked_add(row.1)).ok_or_else(|| field_error("expense_ids", "O total excede o limite permitido."))?;
        let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
        let month = selected.iter().map(|row| &row.5[..7]).min().unwrap_or(&today[..7]);
        let reference = format!("{}/{}", &month[5..7], &month[..4]);
        let due_on = due.to_string();
        let competence_month = format!("{month}-01");
        let title_description = format!("Reembolso de despesas — Ref. {reference}");
        let title_ids = finance::create_titles_tx(
            tx,
            firm_id,
            finance::NewTitle {
                kind: "receber",
                category_id,
                default_account_id: None,
                contact_id: Some(contact_id),
                legal_case_id: None,
                description: &title_description,
                document_number: None,
                issued_on: &today,
                due_on: &due_on,
                competence_month: &competence_month,
                amount_cents: amount,
                installments: 1,
                created_by,
                audit_user_id,
            },
        )
        .await?;
        let title_id = *title_ids.first().ok_or_else(|| laravel::abort(500))?;
        for (expense_id,allocation_cents, ..) in &selected {
            tx.query("INSERT INTO case_expense_title_links (firm_id,expense_id,title_id,allocation_cents,active) VALUES ($1,$2,$3,$4,TRUE)")
                .bind(firm_id).bind(expense_id).bind(title_id).bind(allocation_cents).insert().await?;
        }
        tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
        for expense_id in &ids {
            tx.query("UPDATE case_expenses SET status='em_reembolso',updated_at=now() WHERE firm_id=$1 AND id=$2")
                .bind(firm_id).bind(expense_id).update().await?;
        }
        tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        audit(tx, firm_id, audit_user_id, "finance.expense.reimbursement_requested", "FinanceTitle", title_id,
            json!({"kind":"reembolso","expense_ids":ids})).await?;
        Ok(title_id)
    }).await
}

pub(crate) async fn lock_title_expenses_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "SELECT e.id FROM case_expense_title_links l JOIN case_expenses e ON e.firm_id=l.firm_id AND e.id=l.expense_id
        WHERE l.firm_id=$1 AND l.title_id=$2 AND l.active ORDER BY e.id FOR UPDATE OF e",
    )
    .bind(firm_id)
    .bind(title_id)
    .select_as::<(i64,)>()
    .await?;
    Ok(())
}

/// Client settlements allocate oldest first; opposing-party receipts stay with their recorded expense.
pub(crate) async fn allocate_settlement_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
    settlement_id: i64,
    principal_cents: i64,
    source: &str,
    opposing_expense_id: Option<i64>,
) -> laravel::Result<()> {
    let shares = tx
        .query(
            "SELECT l.expense_id,l.allocation_cents,e.incurred_on::text
        FROM case_expense_title_links l JOIN case_expenses e ON e.firm_id=l.firm_id AND e.id=l.expense_id
        WHERE l.firm_id=$1 AND l.title_id=$2 AND l.active ORDER BY e.incurred_on,e.id",
        )
        .bind(firm_id)
        .bind(title_id)
        .select_as::<(i64, i64, String)>()
        .await?;
    if shares.is_empty() {
        return Ok(());
    }
    if source == "opposing_party" {
        let expense_id = opposing_expense_id.ok_or_else(|| laravel::abort(500))?;
        let allocation_cents = shares
            .iter()
            .find(|share| share.0 == expense_id)
            .map(|share| share.1)
            .ok_or_else(|| field_error("expense_id", "A despesa não pertence ao título de reembolso."))?;
        let allocated = tx
            .query(
                "SELECT COALESCE(sum(a.amount_cents),0)::bigint
                FROM case_expense_settlement_allocations a
                JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id
                WHERE a.firm_id=$1 AND a.title_id=$2 AND a.expense_id=$3 AND s.reversed_by_entry_id IS NULL",
            )
            .bind(firm_id)
            .bind(title_id)
            .bind(expense_id)
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let remaining = allocation_cents.saturating_sub(allocated);
        if principal_cents > remaining {
            return Err(field_error(
                "principal_brl",
                "A baixa excede o saldo da despesa vinculada.",
            ));
        }
        tx.query("INSERT INTO case_expense_settlement_allocations(firm_id,settlement_id,expense_id,title_id,amount_cents,source)
            VALUES($1,$2,$3,$4,$5,$6)")
            .bind(firm_id)
            .bind(settlement_id)
            .bind(expense_id)
            .bind(title_id)
            .bind(principal_cents)
            .bind(source)
            .insert()
            .await?;
        return Ok(());
    }
    let mut remaining = principal_cents;
    for (expense_id, allocation_cents, _) in shares {
        if remaining == 0 {
            break;
        }
        let allocated = tx
            .query(
                "SELECT COALESCE(sum(a.amount_cents),0)::bigint
            FROM case_expense_settlement_allocations a
            JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id
            WHERE a.firm_id=$1 AND a.title_id=$2 AND a.expense_id=$3 AND s.reversed_by_entry_id IS NULL",
            )
            .bind(firm_id)
            .bind(title_id)
            .bind(expense_id)
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        let share_left = allocation_cents.saturating_sub(allocated);
        let amount = remaining.min(share_left);
        if amount > 0 {
            tx.query("INSERT INTO case_expense_settlement_allocations(firm_id,settlement_id,expense_id,title_id,amount_cents,source)
                VALUES($1,$2,$3,$4,$5,$6)")
                .bind(firm_id).bind(settlement_id).bind(expense_id).bind(title_id).bind(amount).bind(source).insert().await?;
            remaining -= amount;
        }
    }
    if remaining != 0 {
        return Err(field_error(
            "principal_brl",
            "A baixa excede o saldo das despesas vinculadas.",
        ));
    }
    Ok(())
}

/// Keep expense state in the same transaction as #47 title cancellation, settlement and undo operations.
pub(crate) async fn sync_title_lifecycle_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    let status = tx
        .query("SELECT status FROM finance_titles WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if status == "cancelado" {
        tx.query("SET LOCAL actaz.case_expense_title_link='on'")
            .statement()
            .await?;
        tx.query("UPDATE case_expense_title_links SET active=FALSE WHERE firm_id=$1 AND title_id=$2 AND active")
            .bind(firm_id)
            .bind(title_id)
            .update()
            .await?;
        tx.query("SET LOCAL actaz.case_expense_title_link='off'")
            .statement()
            .await?;
        tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
        tx.query("UPDATE case_expenses SET status='registrada',
            funding_state=CASE WHEN funding_state='adiantada_escritorio_ja_reembolsada' THEN 'adiantada_escritorio_pendente' ELSE funding_state END,
            updated_at=now() WHERE firm_id=$1 AND id IN (SELECT expense_id FROM case_expense_title_links WHERE firm_id=$1 AND title_id=$2)")
            .bind(firm_id).bind(title_id).update().await?;
        tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        return Ok(());
    }
    tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
    if status == "quitado" {
        tx.query("UPDATE case_expenses SET status='reembolsada',
            funding_state=CASE WHEN funding_state='adiantada_escritorio_pendente' THEN 'adiantada_escritorio_ja_reembolsada' ELSE funding_state END,
            updated_at=now()
            WHERE firm_id=$1 AND id IN (SELECT expense_id FROM case_expense_title_links WHERE firm_id=$1 AND title_id=$2 AND active)")
            .bind(firm_id).bind(title_id).update().await?;
    } else if status == "aberto" || status == "parcial" {
        tx.query("UPDATE case_expenses SET status='em_reembolso',
            funding_state=CASE WHEN funding_state='adiantada_escritorio_ja_reembolsada' THEN 'adiantada_escritorio_pendente' ELSE funding_state END,
            updated_at=now()
            WHERE firm_id=$1 AND id IN (SELECT expense_id FROM case_expense_title_links WHERE firm_id=$1 AND title_id=$2 AND active)")
            .bind(firm_id).bind(title_id).update().await?;
    }
    tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
    Ok(())
}

pub(crate) async fn settle_client_fund_expense_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
    let changed=tx.query("UPDATE case_expenses SET status='reembolsada',funding_state='adiantada_escritorio_ja_reembolsada',updated_at=now()
        WHERE firm_id=$1 AND id=$2 AND status IN ('registrada','em_reembolso') AND funding_state='adiantada_escritorio_pendente'")
        .bind(firm_id).bind(expense_id).update().await?;
    tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
    if changed == 0 {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub(crate) async fn restore_client_fund_expense_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    expense_id: i64,
    previous_status: &str,
    previous_funding_state: &str,
) -> laravel::Result<()> {
    if !matches!(previous_status, "registrada" | "em_reembolso")
        || previous_funding_state != "adiantada_escritorio_pendente"
    {
        return Err(laravel::abort(500));
    }
    tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
    let changed = tx
        .query(
            "UPDATE case_expenses SET status=$1,funding_state=$2,updated_at=now()
        WHERE firm_id=$3 AND id=$4 AND status='reembolsada' AND funding_state='adiantada_escritorio_ja_reembolsada'",
        )
        .bind(previous_status)
        .bind(previous_funding_state)
        .bind(firm_id)
        .bind(expense_id)
        .update()
        .await?;
    tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
    if changed == 0 {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub async fn list_unbilled_reimbursable(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<Expense>> {
    // Eligibility is applied in SQL before ordering so older valid expenses are never hidden behind ineligible rows.
    let rows = db::query!(
        "SELECT e.id,e.legal_case_id,CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
            lc.contact_id,c.name AS contact_name,e.incurred_on::text AS incurred_on,
            e.amount_cents - COALESCE((SELECT sum(op.firm_cents) FROM case_expense_opponent_reimbursements op
                WHERE op.firm_id=e.firm_id AND op.expense_id=e.id AND op.firm_entry_id IS NOT NULL
                  AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)),0)::bigint AS amount_cents,
            (SELECT COALESCE(sum(op.firm_cents),0)::bigint FROM case_expense_opponent_reimbursements op
                WHERE op.firm_id=e.firm_id AND op.expense_id=e.id
                  AND op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)) AS opponent_reimbursed_cents,
            e.category_id,fc.name AS category_name,e.description_encrypted AS description,e.supplier_encrypted AS supplier,
            e.reimbursable,e.funding_state,e.status,e.paid_on::text AS paid_on,
            (SELECT count(*) FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)::bigint AS receipt_count,
            NULL::bigint AS reimbursement_title_id
         FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         WHERE e.firm_id={firm_id} AND lc.contact_id={contact_id} AND e.status='registrada' AND e.invoice_id IS NULL
           AND e.funding_state='adiantada_escritorio_pendente' AND e.reimbursable
           AND EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
           AND NOT EXISTS(SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)
           AND e.amount_cents > COALESCE((SELECT sum(op.firm_cents) FROM case_expense_opponent_reimbursements op
                WHERE op.firm_id=e.firm_id AND op.expense_id=e.id AND op.firm_entry_id IS NOT NULL
                  AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)),0)
         ORDER BY e.incurred_on,e.id"
    )
    .select_as::<StoredExpense>()
    .await?;
    rows.into_iter().map(expense_from_row).collect()
}

pub async fn opponent_reimbursement(
    firm_id: i64,
    expense_id: i64,
    account_id: i64,
    amount_cents: i64,
    received_on: &str,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    if amount_cents <= 0 || received_on.parse::<laravel::time::civil::Date>().is_err() {
        return Err(field_error(
            "amount_brl",
            "Informe um valor positivo e uma data válida.",
        ));
    }
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        if !user_can_manage_tx(tx, firm_id, audit_user_id).await? { return Err(laravel::abort(403)); }
        tx.query("SELECT id FROM case_expenses WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(expense_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let categories = tx.query("SELECT id,code,nature,active FROM finance_categories WHERE firm_id=$1 AND code IN ('reembolso_despesas','valores_terceiros') ORDER BY id FOR SHARE")
            .bind(firm_id).select_as::<(i64,String,String,bool)>().await?;
        let active = tx.query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
            .bind(firm_id).bind(account_id).scalar::<bool>().await?.ok_or_else(|| laravel::abort(404))?;
        if !active { return Err(field_error("account_id", "Selecione uma conta ativa.")); }
        let active_link = tx.query("SELECT title_id,allocation_cents FROM case_expense_title_links WHERE firm_id=$1 AND expense_id=$2 AND active")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,i64)>().await?;
        let linked_title = if let Some((title_id,share)) = active_link {
            let title = tx.query("SELECT id,category_id,status,amount_cents,competence_month::text FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
                .bind(firm_id).bind(title_id).select_one_as::<(i64,i64,String,i64,String)>().await?.ok_or_else(|| laravel::abort(404))?;
            Some((title.0,share,title.1,title.2,title.3,title.4))
        } else { None };
        if let Some((title_id,_,_,_,_,_)) = linked_title.as_ref() {
            lock_title_expenses_tx(tx, firm_id, *title_id).await?;
        }
        let expense = tx.query("SELECT amount_cents,funding_state,status,legal_case_id,incurred_on::text FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,i64,String)>().await?.ok_or_else(|| laravel::abort(404))?;
        if expense.2 == "cancelada" {
            return Err(field_error("expense_id", "Não é possível registrar reembolso para uma despesa cancelada."));
        }
        let pending_advance = expense.1 == "adiantada_escritorio_pendente";
        let income_category = categories.iter().find(|row| row.1 == "reembolso_despesas" && row.2 == "receita" && row.3).map(|row| row.0);
        let mut firm_share = 0_i64;
        let open_title = linked_title.as_ref().filter(|row| pending_advance && matches!(row.3.as_str(), "aberto" | "parcial"));
        if let Some((title_id, allocation_cents, _, _, _, _)) = open_title {
            let paid_share = tx.query("SELECT COALESCE(sum(a.amount_cents),0)::bigint
                FROM case_expense_settlement_allocations a JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id
                WHERE a.firm_id=$1 AND a.title_id=$2 AND a.expense_id=$3 AND s.reversed_by_entry_id IS NULL")
                .bind(firm_id).bind(title_id).bind(expense_id).scalar::<i64>().await?.unwrap_or(0);
            firm_share = allocation_cents.saturating_sub(paid_share);
        } else if pending_advance && linked_title.is_none() {
            let already_received = tx.query("SELECT COALESCE(sum(op.firm_cents) FILTER (WHERE op.firm_entry_id IS NOT NULL AND NOT EXISTS(
                    SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)),0)::bigint
                FROM case_expense_opponent_reimbursements op WHERE op.firm_id=$1 AND op.expense_id=$2")
                .bind(firm_id).bind(expense_id).scalar::<i64>().await?.unwrap_or(0);
            firm_share = expense.0.saturating_sub(already_received);
        }
        let firm_cents = amount_cents.min(firm_share);
        let client_cents = amount_cents - firm_cents;
        if firm_cents > 0 && income_category.is_none() { return Err(laravel::abort(404)); }
        let mut firm_entry_id = None;
        if let Some((title_id, _, title_category, _, _, _)) = open_title {
            if Some(*title_category) != income_category {
                return Err(field_error("expense_id", "A categoria do título não é compatível com o reembolso."));
            }
            if firm_cents > 0 {
                firm_entry_id = Some(finance::settle_title_from_opponent_tx(tx, firm_id, *title_id, expense_id, finance::NewSettlement {
                    account_id, principal_cents: firm_cents, acrescimo_cents: 0, desconto_cents: 0,
                    paid_on: received_on, created_by, audit_user_id,
                }).await?);
            }
        }
        let contact_id = case_contact(tx, firm_id, expense.3).await?;
        if firm_cents > 0 && open_title.is_none() {
            firm_entry_id = Some(finance::create_entry_tx(tx, firm_id, finance::NewEntry {
                account_id, category_id: income_category.unwrap(), amount_cents: firm_cents, direction: "entrada",
                occurred_on: received_on, competence_month: &format!("{}-01", &received_on[..7]),
                description: "Reembolso pela parte contrária", contact_id, legal_case_id: Some(expense.3), created_by, audit_user_id,
            }).await?);
        }
        let mut client_entry_id = None;
        if client_cents > 0 {
            let client_fund_id = crate::services::client_funds::create_receipt_tx(
                tx,
                firm_id,
                crate::services::client_funds::NewReceipt {
                    contact_id: contact_id.ok_or_else(|| field_error("expense_id", "Vincule a despesa a um cliente."))?,
                    legal_case_id: Some(expense.3),
                    origin: "reembolso_parte_contraria",
                    gross_cents: client_cents,
                    cleared_on: received_on,
                    description: "Reembolso da parte contrária destinado ao cliente",
                    account_id,
                    created_by,
                    audit_user_id,
                },
            )
            .await?;
            client_entry_id = tx.query("SELECT entry_id FROM client_fund_receipts WHERE firm_id=$1 AND id=$2")
                .bind(firm_id).bind(client_fund_id).scalar::<i64>().await?;
        }
        let title_id = open_title.map(|row| row.0);
        tx.query("INSERT INTO case_expense_opponent_reimbursements(firm_id,expense_id,account_id,amount_cents,firm_cents,client_cents,received_on,firm_entry_id,client_entry_id,created_by)
            VALUES($1,$2,$3,$4,$5,$6,$7::date,$8,$9,$10)")
            .bind(firm_id).bind(expense_id).bind(account_id).bind(amount_cents).bind(firm_cents).bind(client_cents)
            .bind(received_on).bind(firm_entry_id).bind(client_entry_id).bind(created_by).insert().await?;
        if pending_advance && open_title.is_none() && firm_cents >= firm_share {
            tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
            tx.query("UPDATE case_expenses SET funding_state='adiantada_escritorio_ja_reembolsada',status='reembolsada',updated_at=now() WHERE firm_id=$1 AND id=$2")
                .bind(firm_id).bind(expense_id).update().await?;
            tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        }
        let return_entry_id = firm_entry_id.or(client_entry_id).ok_or_else(|| laravel::abort(500))?;
        let metadata = match (firm_entry_id,client_entry_id,title_id) {
            (Some(firm_entry_id),Some(client_entry_id),Some(title_id)) => json!({"kind":"opponent_reimbursement","firm_entry_id":firm_entry_id,"client_entry_id":client_entry_id,"title_id":title_id}),
            (Some(firm_entry_id),Some(client_entry_id),None) => json!({"kind":"opponent_reimbursement","firm_entry_id":firm_entry_id,"client_entry_id":client_entry_id}),
            (Some(entry_id),None,Some(title_id)) => json!({"kind":"opponent_reimbursement","entry_id":entry_id,"title_id":title_id}),
            (Some(entry_id),None,None) | (None,Some(entry_id),None) => json!({"kind":"opponent_reimbursement","entry_id":entry_id}),
            (None,Some(entry_id),Some(title_id)) => json!({"kind":"opponent_reimbursement","entry_id":entry_id,"title_id":title_id}),
            _ => return Err(laravel::abort(500)),
        };
        audit(tx,firm_id,audit_user_id,"finance.expense.opponent_reimbursed","CaseExpense",expense_id,metadata).await?;
        Ok(return_entry_id)
    }).await
}

fn expense_from_row(row: StoredExpense) -> laravel::Result<Expense> {
    Ok(Expense {
        id: row.id,
        legal_case_id: Some(row.legal_case_id),
        case_reference: row.case_reference,
        contact_id: row.contact_id,
        contact_name: row.contact_name,
        incurred_on: row.incurred_on,
        amount_cents: row.amount_cents.to_string(),
        opponent_reimbursed_cents: row.opponent_reimbursed_cents.to_string(),
        category_id: row.category_id,
        category_name: row.category_name,
        description: row.description.as_str().to_owned(),
        supplier: row.supplier.map(|value| value.as_str().to_owned()),
        reimbursable: row.reimbursable,
        funding_state: row.funding_state,
        status: row.status,
        paid_on: row.paid_on,
        receipt_count: row.receipt_count,
        reimbursement_title_id: row.reimbursement_title_id,
        receipts: Vec::new(),
    })
}

fn validate_expense(input: &NewExpense<'_>) -> laravel::Result<()> {
    if input.amount_cents <= 0
        || input.description.trim().is_empty()
        || input.description.chars().count() > 140
        || input
            .supplier
            .is_some_and(|value| value.trim().is_empty() || value.chars().count() > 80)
        || ![
            "paga_pelo_cliente",
            "adiantada_escritorio_pendente",
            "adiantada_escritorio_ja_reembolsada",
        ]
        .contains(&input.funding_state)
        || (input.funding_state != "paga_pelo_cliente" && input.paid_on.is_none())
        || (input.payment_account_id.is_some() && input.funding_state == "paga_pelo_cliente")
    {
        return Err(field_error(
            "description",
            "Confira os dados da despesa, do custeio e do pagamento.",
        ));
    }
    Ok(())
}

async fn require_expense_category(tx: &mut AnyTransaction<'_>, firm_id: i64, category_id: i64) -> laravel::Result<()> {
    let nature = tx
        .query("SELECT nature FROM finance_categories WHERE firm_id=$1 AND id=$2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(category_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if nature != "despesa" {
        return Err(field_error("category_id", "Selecione uma categoria ativa de despesa."));
    }
    Ok(())
}

async fn case_contact(tx: &mut AnyTransaction<'_>, firm_id: i64, legal_case_id: i64) -> laravel::Result<Option<i64>> {
    tx.query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(legal_case_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn active_payment_entry(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    expense_id: i64,
) -> laravel::Result<Option<(i64, i64, i64, i64, String, String, Option<i64>, Option<i64>)>> {
    tx.query(
        "SELECT e.id,e.account_id,e.category_id,e.amount_cents,e.occurred_on::text,e.competence_month::text,
            l.contact_id,l.legal_case_id
         FROM case_expense_payment_links p
         JOIN finance_entries e ON e.firm_id=p.firm_id AND e.id=p.entry_id
         LEFT JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=e.id
         WHERE p.firm_id=$1 AND p.expense_id=$2
           AND NOT EXISTS(SELECT 1 FROM finance_entries r WHERE r.firm_id=e.firm_id AND r.reverses_entry_id=e.id)
         ORDER BY p.entry_id DESC LIMIT 1",
    )
    .bind(firm_id)
    .bind(expense_id)
    .select_one_as::<(i64, i64, i64, i64, String, String, Option<i64>, Option<i64>)>()
    .await
}

async fn user_can_manage_tx(tx: &mut AnyTransaction<'_>, firm_id: i64, user_id: i64) -> laravel::Result<bool> {
    Ok(tx
        .query(
            "SELECT EXISTS(SELECT 1 FROM firm_user fu
        JOIN profile_permission pp ON pp.profile_id=fu.profile_id
        JOIN permissions p ON p.id=pp.permission_id
        WHERE fu.firm_id=$1 AND fu.user_id=$2 AND fu.active AND p.key='finance.manage')",
        )
        .bind(firm_id)
        .bind(user_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false))
}

async fn audit(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    subject: &str,
    id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log (firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES ($1,$2,$3,$4,$5,$6,now())")
        .bind(firm_id).bind(user_id).bind(action).bind(subject).bind(id).bind(metadata).insert().await?;
    Ok(())
}

pub fn receipt_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"%PDF-") {
        Some("application/pdf")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else {
        None
    }
}

pub fn receipt_size_valid(size: usize) -> bool {
    (1..=RECEIPT_MAX_BYTES).contains(&size)
}

pub fn receipt_content_disposition(original_name: &str, mime: &str) -> String {
    let extension = match mime {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        _ => "bin",
    };
    let cleaned = clean_filename(original_name);
    let stem = cleaned
        .rsplit_once('.')
        .map_or(cleaned.as_str(), |(stem, _)| stem)
        .trim();
    let stem = if stem.is_empty() { "comprovante" } else { stem };
    let filename = format!("{stem}.{extension}");
    let fallback = filename
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    let encoded = filename
        .as_bytes()
        .iter()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(byte) {
                char::from(*byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect::<String>();
    format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

fn clean_filename(value: &str) -> String {
    let basename = value.rsplit(['/', '\\']).next().unwrap_or("comprovante");
    let cleaned = basename
        .chars()
        .filter(|character| !character.is_control() && *character != '"' && *character != '\\')
        .take(160)
        .collect::<String>();
    if cleaned.trim().is_empty() {
        "comprovante".to_owned()
    } else {
        cleaned
    }
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
