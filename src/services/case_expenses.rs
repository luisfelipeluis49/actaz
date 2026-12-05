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
    pub legal_case_id: i64,
    pub case_reference: String,
    pub contact_id: Option<i64>,
    pub contact_name: Option<String>,
    pub incurred_on: String,
    pub amount_cents: String,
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
            json!({"kind":"expense","funding_state":input.funding_state})).await?;
        if let Some(account_id) = input.payment_account_id {
            let description = crypt::encrypt_string("Despesa processual")?;
            let entry_id = tx.query("INSERT INTO finance_entries (firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by) VALUES ($1,$2,$3,$4,'saida',$5::date,date_trunc('month',$6::date)::date,$7,$8) RETURNING id")
                .bind(firm_id).bind(account_id).bind(input.category_id).bind(input.amount_cents)
                .bind(input.paid_on.unwrap_or(input.incurred_on)).bind(input.incurred_on).bind(description).bind(input.created_by)
                .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
            tx.query("INSERT INTO finance_entry_links (firm_id,entry_id,contact_id,legal_case_id) VALUES ($1,$2,$3,$4)")
                .bind(firm_id).bind(entry_id).bind(contact_id).bind(Some(input.legal_case_id)).insert().await?;
            audit(tx, firm_id, input.audit_user_id, "finance.entry.created", "FinanceEntry", entry_id,
                json!({"kind":"saida"})).await?;
        }
        Ok(id)
    }).await
}

pub async fn update(firm_id: i64, expense_id: i64, input: NewExpense<'_>) -> laravel::Result<()> {
    validate_expense(&input)?;
    let description = crypt::encrypt_string(input.description.trim())?;
    let supplier = input.supplier.map(str::trim).map(crypt::encrypt_string).transpose()?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let status = tx.query("SELECT status FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(expense_id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        if status != "registrada" { return Err(field_error("expense", "Só é possível editar despesas registradas.")); }
        require_expense_category(tx, firm_id, input.category_id).await?;
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(input.legal_case_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        if let Some(account_id) = input.payment_account_id {
            tx.query("SELECT id FROM finance_accounts WHERE firm_id=$1 AND id=$2").bind(firm_id).bind(account_id)
                .select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        }
        tx.query("UPDATE case_expenses SET legal_case_id=$1,incurred_on=$2::date,amount_cents=$3,category_id=$4,description_encrypted=$5,supplier_encrypted=$6,reimbursable=$7,funding_state=$8,paid_on=$9::date,updated_at=now() WHERE firm_id=$10 AND id=$11")
            .bind(input.legal_case_id).bind(input.incurred_on).bind(input.amount_cents).bind(input.category_id)
            .bind(description).bind(supplier).bind(input.reimbursable).bind(input.funding_state).bind(input.paid_on)
            .bind(firm_id).bind(expense_id).update().await?;
        audit(tx, firm_id, input.audit_user_id, "finance.expense.updated", "CaseExpense", expense_id,
            json!({"kind":"expense","funding_state":input.funding_state})).await?;
        Ok(())
    }).await
}

pub async fn cancel(firm_id: i64, expense_id: i64, reason: &str, audit_user_id: i64) -> laravel::Result<()> {
    if reason.trim().is_empty() || reason.chars().count() > 160 {
        return Err(field_error(
            "reason",
            "Informe o motivo do cancelamento (até 160 caracteres).",
        ));
    }
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        tx.query("SELECT id FROM case_expenses WHERE firm_id=$1 AND id=$2 AND status='registrada' FOR UPDATE")
            .bind(firm_id).bind(expense_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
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
        detect_mime(&bytes).ok_or_else(|| field_error("receipt", "Envie um arquivo PDF, JPEG ou PNG válido."))?;
    if bytes.is_empty() || bytes.len() > 10 * 1024 * 1024 {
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
    storage::put(&key, bytes).await?;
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
    Ok((contents, row.mime_type, row.original_name.as_str().to_owned()))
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
        let mut selected = Vec::new();
        for expense_id in &ids {
            let row = tx.query("SELECT e.amount_cents,e.funding_state,e.status,e.incurred_on::text,lc.contact_id FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id WHERE e.firm_id=$1 AND e.id=$2 FOR UPDATE OF e")
                .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,String,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
            let receipt = tx.query("SELECT EXISTS(SELECT 1 FROM case_expense_receipts WHERE firm_id=$1 AND expense_id=$2)").bind(firm_id).bind(expense_id).scalar::<bool>().await?.unwrap_or(false);
            selected.push((*expense_id,row.0,row.1,row.2,row.3,row.4,receipt));
        }
        let eligible = selected.iter().all(|row| row.2 == "adiantada_escritorio_pendente" && row.3 == "registrada");
        if !eligible { return Err(field_error("expense_ids", "Selecione despesas adiantadas pelo escritório ainda não reembolsadas.")); }
        let missing = selected.iter().filter(|row| !row.6).map(|row| row.0.to_string()).collect::<Vec<_>>();
        if !missing.is_empty() { return Err(field_error("missing_receipts", &format!("Inclua ao menos um comprovante nas despesas: {}.", missing.join(", ")))); }
        let contact_id = selected[0].5.ok_or_else(|| field_error("expense_ids", "As despesas precisam estar vinculadas a um cliente."))?;
        let same_client = selected.iter().all(|row| row.5 == Some(contact_id));
        if !same_client { return Err(field_error("expense_ids", "Selecione despesas de um único cliente.")); }
        let client_type = tx.query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(contact_id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        if client_type != "client" { return Err(field_error("expense_ids", "O reembolso exige despesas de um cliente.")); }
        let category_id = tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='reembolso_despesas' AND nature='receita' AND active FOR SHARE")
            .bind(firm_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let amount = selected.iter().try_fold(0_i64, |sum,row| sum.checked_add(row.1)).ok_or_else(|| field_error("expense_ids", "O total excede o limite permitido."))?;
        let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
        let month = selected.iter().map(|row| &row.4[..7]).min().unwrap_or(&today[..7]);
        let description = crypt::encrypt_string(&format!("Reembolso de despesas — Ref. {month}"))?;
        let title_id = tx.query("INSERT INTO finance_titles (firm_id,kind,category_id,description,issued_on,due_on,competence_month,amount_cents,created_by) VALUES ($1,'receber',$2,$3,$4::date,$5::date,$6::date,$7,$8) RETURNING id")
            .bind(firm_id).bind(category_id).bind(description).bind(&today).bind(due.to_string())
            .bind(format!("{month}-01")).bind(amount).bind(created_by).insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        tx.query("INSERT INTO finance_title_links (firm_id,title_id,contact_id,legal_case_id) VALUES ($1,$2,$3,NULL)")
            .bind(firm_id).bind(title_id).bind(contact_id).insert().await?;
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
        audit(tx, firm_id, audit_user_id, "finance.title.created", "FinanceTitle", title_id,
            json!({"kind":"receber"})).await?;
        audit(tx, firm_id, audit_user_id, "finance.expense.reimbursement_requested", "FinanceTitle", title_id,
            json!({"kind":"reembolso","expense_ids":ids})).await?;
        Ok(title_id)
    }).await
}

pub async fn list_unbilled_reimbursable(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<Expense>> {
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
        .filter(|expense| expense.reimbursable && expense.reimbursement_title_id.is_none())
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
    let encrypted = crypt::encrypt_string("Reembolso pela parte contrária")?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let snapshot = tx.query("SELECT amount_cents,funding_state,status,legal_case_id,category_id FROM case_expenses WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,i64,i64)>().await?.ok_or_else(|| laravel::abort(404))?;
        let liability = snapshot.1 != "adiantada_escritorio_pendente";
        let category_id = if liability {
            tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='valores_terceiros' AND nature='passivo_terceiros' AND active FOR SHARE")
                .bind(firm_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?
        } else {
            tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='reembolso_despesas' AND nature='receita' AND active FOR SHARE")
                .bind(firm_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?
        };
        let active = tx.query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
            .bind(firm_id).bind(account_id).scalar::<bool>().await?.ok_or_else(|| laravel::abort(404))?;
        if !active { return Err(field_error("account_id", "Selecione uma conta ativa.")); }
        let expense = tx.query("SELECT amount_cents,funding_state,status,legal_case_id,category_id FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,i64,i64)>().await?.ok_or_else(|| laravel::abort(404))?;
        let already_received = tx.query("SELECT COALESCE(sum(amount_cents),0)::bigint FROM case_expense_opponent_reimbursements WHERE firm_id=$1 AND expense_id=$2")
            .bind(firm_id).bind(expense_id).scalar::<i64>().await?.unwrap_or(0);
        if expense.2 == "cancelada" || amount_cents > expense.0.saturating_sub(already_received) {
            return Err(field_error("amount_brl", "O reembolso excede o valor ainda não recebido desta despesa."));
        }
        let contact_id = case_contact(tx, firm_id, expense.3).await?;
        let title = tx.query("SELECT t.id,t.category_id,t.amount_cents,t.status,t.competence_month::text FROM case_expense_title_links l JOIN finance_titles t ON t.firm_id=l.firm_id AND t.id=l.title_id WHERE l.firm_id=$1 AND l.expense_id=$2")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,i64,i64,String,String)>().await?;
        let Some((title_id,title_category,title_amount,title_status,competence)) = title.filter(|row| matches!(row.3.as_str(),"aberto"|"parcial")) else {
            let description = encrypted.clone();
            let entry_id = tx.query("INSERT INTO finance_entries (firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by) VALUES ($1,$2,$3,$4,'entrada',$5::date,date_trunc('month',$5::date)::date,$6,$7) RETURNING id")
                .bind(firm_id).bind(account_id).bind(category_id).bind(amount_cents).bind(received_on).bind(description).bind(created_by)
                .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
            tx.query("INSERT INTO finance_entry_links (firm_id,entry_id,contact_id,legal_case_id) VALUES ($1,$2,$3,$4)")
                .bind(firm_id).bind(entry_id).bind(contact_id).bind(Some(expense.3)).insert().await?;
            tx.query("INSERT INTO case_expense_opponent_reimbursements (firm_id,expense_id,account_id,amount_cents,received_on,entry_id,created_by) VALUES ($1,$2,$3,$4,$5::date,$6,$7)")
                .bind(firm_id).bind(expense_id).bind(account_id).bind(amount_cents).bind(received_on).bind(entry_id).bind(created_by).insert().await?;
            if !liability && already_received + amount_cents >= expense.0 {
                tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
                tx.query("UPDATE case_expenses SET funding_state='adiantada_escritorio_ja_reembolsada',updated_at=now() WHERE firm_id=$1 AND id=$2")
                    .bind(firm_id).bind(expense_id).update().await?;
                tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
            }
            audit(tx,firm_id,audit_user_id,"finance.expense.opponent_reimbursed","CaseExpense",expense_id,
                json!({"kind":"opponent_reimbursement","entry_id":entry_id,"liability":liability})).await?;
            audit(tx,firm_id,audit_user_id,"finance.entry.created","FinanceEntry",entry_id,json!({"kind":"entrada"})).await?;
            return Ok(entry_id);
        };
        if title_category != category_id && !liability { return Err(field_error("expense_id", "A categoria do título não é compatível com o reembolso.")); }
        let paid = tx.query("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id=$1 AND title_id=$2 AND reversed_by_entry_id IS NULL")
            .bind(firm_id).bind(title_id).scalar::<i64>().await?.unwrap_or(0);
        if amount_cents > title_amount.saturating_sub(paid) { return Err(field_error("amount_brl", "O reembolso excede o saldo do título vinculado.")); }
        let entry_id = tx.query("INSERT INTO finance_entries (firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by) VALUES ($1,$2,$3,$4,'entrada',$5::date,$6::date,$7,$8) RETURNING id")
            .bind(firm_id).bind(account_id).bind(title_category).bind(amount_cents).bind(received_on).bind(competence).bind(encrypted).bind(created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        tx.query("INSERT INTO finance_entry_links (firm_id,entry_id,contact_id,legal_case_id) VALUES ($1,$2,$3,$4)")
            .bind(firm_id).bind(entry_id).bind(contact_id).bind(Some(expense.3)).insert().await?;
        tx.query("INSERT INTO finance_title_settlements (firm_id,title_id,entry_id,principal_cents,acrescimo_cents,desconto_cents,paid_on) VALUES ($1,$2,$3,$4,0,0,$5::date)")
            .bind(firm_id).bind(title_id).bind(entry_id).bind(amount_cents).bind(received_on).insert().await?;
        tx.query("INSERT INTO case_expense_opponent_reimbursements (firm_id,expense_id,account_id,amount_cents,received_on,entry_id,created_by) VALUES ($1,$2,$3,$4,$5::date,$6,$7)")
            .bind(firm_id).bind(expense_id).bind(account_id).bind(amount_cents).bind(received_on).bind(entry_id).bind(created_by).insert().await?;
        audit(tx,firm_id,audit_user_id,"finance.expense.opponent_reimbursed","CaseExpense",expense_id,
            json!({"kind":"opponent_reimbursement","entry_id":entry_id,"title_id":title_id})).await?;
        audit(tx,firm_id,audit_user_id,"finance.title.settled","FinanceTitle",title_id,
            json!({"kind":"receber","opponent_reimbursement":true})).await?;
        Ok(entry_id)
    }).await
}

fn expense_from_row(row: StoredExpense) -> laravel::Result<Expense> {
    Ok(Expense {
        id: row.id,
        legal_case_id: row.legal_case_id,
        case_reference: row.case_reference,
        contact_id: row.contact_id,
        contact_name: row.contact_name,
        incurred_on: row.incurred_on,
        amount_cents: row.amount_cents.to_string(),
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
        || (input.funding_state == "paga_pelo_cliente" && input.payment_account_id.is_some())
        || (input.payment_account_id.is_some() && input.funding_state != "adiantada_escritorio_pendente")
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

fn detect_mime(bytes: &[u8]) -> Option<&'static str> {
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
