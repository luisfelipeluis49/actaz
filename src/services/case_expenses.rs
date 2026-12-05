//! Case expenses and reimbursement operations for finance legal rules 9, 10, 17 and 22.
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::http::UploadedFile;
use laravel::storage;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::services::finance;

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
    case_id: Option<i64>,
    contact_id: Option<i64>,
    status: Option<&str>,
    funding_state: Option<&str>,
) -> laravel::Result<Vec<Expense>> {
    let rows = db::query!(
        "SELECT e.id,e.legal_case_id,
            CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number, lc.title) END AS case_reference,
            lc.contact_id,c.name AS contact_name,e.incurred_on::text AS incurred_on,e.amount_cents,
            (SELECT COALESCE(sum(op.amount_cents),0)::bigint FROM case_expense_opponent_reimbursements op
              WHERE op.firm_id=e.firm_id AND op.expense_id=e.id) AS opponent_reimbursed_cents,
            e.category_id,fc.name AS category_name,e.description_encrypted AS description,e.supplier_encrypted AS supplier,
            e.reimbursable,e.funding_state,e.status,e.paid_on::text AS paid_on,
            (SELECT count(*) FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)::bigint AS receipt_count,
            l.title_id AS reimbursement_title_id
         FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         LEFT JOIN contacts c ON c.firm_id=lc.firm_id AND c.id=lc.contact_id
         JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id
         WHERE e.firm_id={firm_id} AND ({case_id}::bigint IS NULL OR e.legal_case_id={case_id}::bigint)
           AND ({contact_id}::bigint IS NULL OR lc.contact_id={contact_id}::bigint)
           AND ({status}::text IS NULL OR e.status={status}::text)
           AND ({funding_state}::text IS NULL OR e.funding_state={funding_state}::text)
         ORDER BY e.incurred_on DESC,e.id DESC LIMIT 500"
    )
    .select_as::<StoredExpense>()
    .await?;
    rows.into_iter().map(expense_from_row).collect()
}

pub async fn one(firm_id: i64, expense_id: i64) -> laravel::Result<Expense> {
    list(firm_id, None, None, None, None)
        .await?
        .into_iter()
        .find(|expense| expense.id == expense_id)
        .ok_or_else(|| laravel::abort(404))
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
        let current_payment = active_payment_entry(tx, firm_id, expense_id).await?;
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
        let status = tx.query("SELECT status FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(expense_id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        if status != "registrada" { return Err(field_error("expense", "Só é possível editar despesas registradas.")); }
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
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let payment = active_payment_entry(tx, firm_id, expense_id).await?;
        if let Some(payment) = &payment {
            tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id).bind(payment.2).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
            tx.query("SELECT id FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id).bind(payment.1).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        }
        tx.query("SELECT id FROM case_expenses WHERE firm_id=$1 AND id=$2 AND status='registrada' FOR UPDATE")
            .bind(firm_id).bind(expense_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        if let Some(payment) = payment {
            let reversed_on = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
            finance::reverse_entry_tx(
                tx,
                firm_id,
                payment.0,
                reason.trim(),
                created_by,
                audit_user_id,
                &reversed_on,
            )
            .await?;
        }
        tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
        tx.query("UPDATE case_expenses SET status='cancelada',cancellation_reason=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
            .bind(reason.trim()).bind(firm_id).bind(expense_id).update().await?;
        tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        audit(tx, firm_id, audit_user_id, "finance.expense.cancelled", "CaseExpense", expense_id,
            json!({"kind":"expense"})).await?;
        Ok(())
    }).await
}

pub async fn receipts(firm_id: i64, expense_id: i64) -> laravel::Result<Vec<Receipt>> {
    let rows = db::query!("SELECT id,original_name_encrypted AS original_name,sha256,size_bytes,mime_type,storage_key FROM case_expense_receipts WHERE firm_id={firm_id} AND expense_id={expense_id} ORDER BY id")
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
    let random = db::query!("SELECT gen_random_uuid()::text AS key")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    let extension = match mime {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        _ => "png",
    };
    let key = format!("case-expenses/{firm_id}/{expense_id}/{random}.{extension}");
    // TODO(#59): migrate receipt objects and metadata into the Vault when it lands.
    storage::put(&key, bytes.clone()).await?;
    let result = db::transaction(async |tx| {
        let status = tx.query("SELECT status FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(expense_id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        if status != "registrada" { return Err(field_error("receipt", "Só é possível anexar comprovantes a despesas registradas.")); }
        let id = tx.query("INSERT INTO case_expense_receipts (firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted) VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING id")
            .bind(firm_id).bind(expense_id).bind(&key).bind(checksum).bind(bytes.len() as i64).bind(mime).bind(encrypted_name)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        audit(tx, firm_id, audit_user_id, "finance.expense.receipt_added", "CaseExpenseReceipt", id,
            json!({"kind":"receipt","expense_id":expense_id})).await?;
        Ok(id)
    }).await;
    if result.is_err() {
        let _ = storage::delete(&key).await;
    }
    result
}

pub async fn download_receipt(firm_id: i64, receipt_id: i64) -> laravel::Result<(Vec<u8>, String, String)> {
    let row = db::query!("SELECT id,original_name_encrypted AS original_name,sha256,size_bytes,mime_type,storage_key FROM case_expense_receipts WHERE firm_id={firm_id} AND id={receipt_id}")
        .select_one_as::<StoredReceipt>().await?.ok_or_else(|| laravel::abort(404))?;
    let contents = storage::get_with_limit(&row.storage_key, 10 * 1024 * 1024).await?;
    Ok((contents.to_vec(), row.mime_type, row.original_name.as_str().to_owned()))
}

pub async fn rotate_encrypted_fields() -> laravel::Result<(u64, u64)> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.case_expense_key_rotation='on'").statement().await?;
        let expenses = tx.query("SELECT id,firm_id,description_encrypted,supplier_encrypted FROM case_expenses ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>,Option<Encrypted<String>>)>().await?;
        let mut expense_count = 0;
        for (id,firm_id,description,supplier) in expenses {
            let description = description.uses_previous_key().then(|| crypt::encrypt_string(description.as_str())).transpose()?;
            let supplier = supplier.filter(|value| value.uses_previous_key()).map(|value| crypt::encrypt_string(value.as_str())).transpose()?;
            if description.is_some() || supplier.is_some() {
                tx.query("UPDATE case_expenses SET description_encrypted=COALESCE($1,description_encrypted),supplier_encrypted=COALESCE($2,supplier_encrypted) WHERE firm_id=$3 AND id=$4")
                    .bind(description).bind(supplier).bind(firm_id).bind(id).update().await?;
                expense_count += 1;
            }
        }
        let receipts = tx.query("SELECT id,firm_id,original_name_encrypted FROM case_expense_receipts ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        let mut receipt_count = 0;
        for (id,firm_id,name) in receipts {
            if name.uses_previous_key() {
                let encrypted = crypt::encrypt_string(name.as_str())?;
                tx.query("UPDATE case_expense_receipts SET original_name_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(encrypted).bind(firm_id).bind(id).update().await?;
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
            let row = tx.query("SELECT e.amount_cents,e.funding_state,e.status,e.reimbursable,e.incurred_on::text,lc.contact_id FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id WHERE e.firm_id=$1 AND e.id=$2 FOR UPDATE OF e")
                .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,bool,String,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
            let already_received = tx.query("SELECT COALESCE(sum(amount_cents),0)::bigint FROM case_expense_opponent_reimbursements WHERE firm_id=$1 AND expense_id=$2")
                .bind(firm_id).bind(expense_id).scalar::<i64>().await?.unwrap_or(0);
            let receipt = tx.query("SELECT EXISTS(SELECT 1 FROM case_expense_receipts WHERE firm_id=$1 AND expense_id=$2)").bind(firm_id).bind(expense_id).scalar::<bool>().await?.unwrap_or(false);
            selected.push((*expense_id,row.0.saturating_sub(already_received),row.1,row.2,row.3,row.4,row.5,receipt));
        }
        let eligible = selected.iter().all(|row| row.2 == "adiantada_escritorio_pendente" && row.3 == "registrada" && row.4 && row.1 > 0);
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
        for (expense_id, ..) in &selected {
            tx.query("INSERT INTO case_expense_title_links (firm_id,expense_id,title_id) VALUES ($1,$2,$3)")
                .bind(firm_id).bind(expense_id).bind(title_id).insert().await?;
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

pub async fn list_unbilled_reimbursable(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<Expense>> {
    // TODO(#45): use this net, per-client queue when assembling invoices.
    let available = list(
        firm_id,
        None,
        Some(contact_id),
        Some("registrada"),
        Some("adiantada_escritorio_pendente"),
    )
    .await?;
    Ok(available
        .into_iter()
        .filter_map(|mut expense| {
            if !expense.reimbursable || expense.reimbursement_title_id.is_some() {
                return None;
            }
            let gross = expense.amount_cents.parse::<i64>().ok()?;
            let opponent_reimbursed = expense.opponent_reimbursed_cents.parse::<i64>().ok()?;
            let unbilled = gross.checked_sub(opponent_reimbursed)?.max(0);
            if unbilled == 0 {
                return None;
            }
            expense.amount_cents = unbilled.to_string();
            Some(expense)
        })
        .collect())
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
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let categories = tx.query("SELECT id,code,nature,active FROM finance_categories WHERE firm_id=$1 AND code IN ('reembolso_despesas','valores_terceiros') ORDER BY id FOR SHARE")
            .bind(firm_id).select_as::<(i64,String,String,bool)>().await?;
        let active = tx.query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
            .bind(firm_id).bind(account_id).scalar::<bool>().await?.ok_or_else(|| laravel::abort(404))?;
        if !active { return Err(field_error("account_id", "Selecione uma conta ativa.")); }
        let linked_title_id = tx.query("SELECT title_id FROM case_expense_title_links WHERE firm_id=$1 AND expense_id=$2")
            .bind(firm_id).bind(expense_id).scalar::<i64>().await?;
        let linked_title = if let Some(title_id) = linked_title_id {
            Some(tx.query("SELECT id,category_id,amount_cents,status,competence_month::text FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
                .bind(firm_id).bind(title_id).select_one_as::<(i64,i64,i64,String,String)>().await?.ok_or_else(|| laravel::abort(404))?)
        } else { None };
        let expense = tx.query("SELECT amount_cents,funding_state,status,legal_case_id,category_id FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,i64,i64)>().await?.ok_or_else(|| laravel::abort(404))?;
        if expense.2 == "cancelada" {
            return Err(field_error("expense_id", "Não é possível registrar reembolso para uma despesa cancelada."));
        }
        let pending_advance = expense.1 == "adiantada_escritorio_pendente";
        let (category_id, category_is_active, expected_nature) = if pending_advance {
            categories.iter().find(|row| row.1 == "reembolso_despesas")
                .map(|row| (row.0, row.3, "receita"))
                .ok_or_else(|| laravel::abort(404))?
        } else {
            // TODO(#134): add pass-on and prestação de contas for client-owned funds.
            categories.iter().find(|row| row.1 == "valores_terceiros")
                .map(|row| (row.0, row.3, "passivo_terceiros"))
                .ok_or_else(|| laravel::abort(404))?
        };
        if !category_is_active || !categories.iter().any(|row| row.0 == category_id && row.2 == expected_nature) {
            return Err(laravel::abort(404));
        }
        let already_received = tx.query("SELECT COALESCE(sum(amount_cents),0)::bigint FROM case_expense_opponent_reimbursements WHERE firm_id=$1 AND expense_id=$2")
            .bind(firm_id).bind(expense_id).scalar::<i64>().await?.unwrap_or(0);
        if amount_cents > expense.0.saturating_sub(already_received) {
            return Err(field_error("amount_brl", "O reembolso excede o valor ainda não recebido desta despesa."));
        }
        let contact_id = case_contact(tx, firm_id, expense.3).await?;
        let title = linked_title.filter(|row| pending_advance && matches!(row.3.as_str(), "aberto" | "parcial"));
        if let Some((title_id, title_category, title_amount, _, _)) = title {
            if title_category != category_id {
                return Err(field_error("expense_id", "A categoria do título não é compatível com o reembolso."));
            }
            let paid = tx.query("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL")
                .bind(firm_id).bind(title_id).scalar::<i64>().await?.unwrap_or(0);
            if amount_cents > title_amount.saturating_sub(paid) {
                return Err(field_error("amount_brl", "O reembolso excede o saldo do título vinculado."));
            }
            let entry_id = finance::settle_title_tx(
                tx,
                firm_id,
                title_id,
                finance::NewSettlement {
                    account_id,
                    principal_cents: amount_cents,
                    acrescimo_cents: 0,
                    desconto_cents: 0,
                    paid_on: received_on,
                    created_by,
                    audit_user_id,
                },
            )
            .await?;
            tx.query("INSERT INTO case_expense_opponent_reimbursements (firm_id,expense_id,account_id,amount_cents,received_on,entry_id,created_by) VALUES ($1,$2,$3,$4,$5::date,$6,$7)")
                .bind(firm_id).bind(expense_id).bind(account_id).bind(amount_cents).bind(received_on).bind(entry_id).bind(created_by).insert().await?;
            audit(tx,firm_id,audit_user_id,"finance.expense.opponent_reimbursed","CaseExpense",expense_id,
                json!({"kind":"opponent_reimbursement","entry_id":entry_id,"title_id":title_id})).await?;
            return Ok(entry_id);
        }

        let entry_id = finance::create_entry_tx(
            tx,
            firm_id,
            finance::NewEntry {
                account_id,
                category_id,
                amount_cents,
                direction: "entrada",
                occurred_on: received_on,
                competence_month: &format!("{}-01", &received_on[..7]),
                description: "Reembolso pela parte contrária",
                contact_id,
                legal_case_id: Some(expense.3),
                created_by,
                audit_user_id,
            },
        )
        .await?;
        tx.query("INSERT INTO case_expense_opponent_reimbursements (firm_id,expense_id,account_id,amount_cents,received_on,entry_id,created_by) VALUES ($1,$2,$3,$4,$5::date,$6,$7)")
            .bind(firm_id).bind(expense_id).bind(account_id).bind(amount_cents).bind(received_on).bind(entry_id).bind(created_by).insert().await?;
        if pending_advance && already_received.saturating_add(amount_cents) >= expense.0 {
                tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
                tx.query("UPDATE case_expenses SET funding_state='adiantada_escritorio_ja_reembolsada',status=CASE WHEN status='cancelada' THEN status ELSE 'reembolsada' END,updated_at=now() WHERE firm_id=$1 AND id=$2")
                    .bind(firm_id).bind(expense_id).update().await?;
                tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        }
        audit(tx,firm_id,audit_user_id,"finance.expense.opponent_reimbursed","CaseExpense",expense_id,
            json!({"kind":"opponent_reimbursement","entry_id":entry_id})).await?;
        Ok(entry_id)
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
    (1..=10 * 1024 * 1024).contains(&size)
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
