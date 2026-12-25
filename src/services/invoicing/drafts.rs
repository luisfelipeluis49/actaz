use std::collections::BTreeSet;

use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use super::fees::{FeeKey, add_fee_item_tx};
use super::{
    GENERIC_SERVICE, audit_contact_classification_tx, audit_tx, field_error, lock_firm, member_id, refresh_draft_total,
    valid_month,
};

// This command is intentionally explicit so each user-controlled draft field stays visible at call sites.
#[allow(clippy::too_many_arguments)]
pub async fn create_draft(
    firm_id: i64,
    client_id: i64,
    time_entry_ids: &[i64],
    competence_month: &str,
    public_body_payer: bool,
    client_is_company: Option<bool>,
    free_text: Option<&str>,
    created_by: i64,
) -> laravel::Result<i64> {
    create_draft_with_expenses(
        firm_id,
        client_id,
        time_entry_ids,
        &[],
        competence_month,
        public_body_payer,
        client_is_company,
        free_text,
        created_by,
    )
    .await
}

/// Validated, de-duplicated input for one draft invoice.
struct DraftRequest<'a> {
    firm_id: i64,
    client_id: i64,
    time_ids: BTreeSet<i64>,
    expense_ids: BTreeSet<i64>,
    fees: BTreeSet<FeeKey>,
    competence_month: &'a str,
    public_body_payer: bool,
    client_is_company: Option<bool>,
    client_is_simples_nacional: Option<bool>,
    free_text: Option<&'a str>,
    created_by: i64,
}

#[allow(clippy::too_many_arguments)]
pub async fn create_draft_with_expenses(
    firm_id: i64,
    client_id: i64,
    time_entry_ids: &[i64],
    case_expense_ids: &[i64],
    competence_month: &str,
    public_body_payer: bool,
    client_is_company: Option<bool>,
    free_text: Option<&str>,
    created_by: i64,
) -> laravel::Result<i64> {
    create_draft_with_fiscal(
        firm_id,
        client_id,
        time_entry_ids,
        case_expense_ids,
        competence_month,
        public_body_payer,
        client_is_company,
        None,
        free_text,
        created_by,
    )
    .await
}

/// Creates a draft and applies optional client company/Simples classifications atomically in one transaction.
#[allow(clippy::too_many_arguments)]
pub async fn create_draft_with_fiscal(
    firm_id: i64,
    client_id: i64,
    time_entry_ids: &[i64],
    case_expense_ids: &[i64],
    competence_month: &str,
    public_body_payer: bool,
    client_is_company: Option<bool>,
    client_is_simples_nacional: Option<bool>,
    free_text: Option<&str>,
    created_by: i64,
) -> laravel::Result<i64> {
    let draft = NewDraft {
        client_id,
        time_entry_ids,
        case_expense_ids,
        fees: &[],
        competence_month,
        public_body_payer,
        client_is_company,
        client_is_simples_nacional,
        free_text,
        created_by,
    };
    create_draft_from(firm_id, draft).await
}

/// Everything that a draft can be made of. `created_by` is a user.
pub struct NewDraft<'a> {
    pub client_id: i64,
    pub time_entry_ids: &'a [i64],
    pub case_expense_ids: &'a [i64],
    pub fees: &'a [FeeKey],
    /// The first day of the month.
    pub competence_month: &'a str,
    pub public_body_payer: bool,
    pub client_is_company: Option<bool>,
    pub client_is_simples_nacional: Option<bool>,
    pub free_text: Option<&'a str>,
    pub created_by: i64,
}

pub async fn create_draft_from(firm_id: i64, draft: NewDraft<'_>) -> laravel::Result<i64> {
    validate_draft_input(&draft)?;
    let time_ids = unique_ids(
        draft.time_entry_ids,
        "time_entry_ids",
        "A lista de atividades contém duplicidades.",
    )?;
    let expense_ids = unique_ids(
        draft.case_expense_ids,
        "expense_ids",
        "A lista de despesas contém duplicidades.",
    )?;
    let fees = unique_ids(draft.fees, "fees", "A lista de honorários contém duplicidades.")?;
    let req = DraftRequest {
        firm_id,
        client_id: draft.client_id,
        time_ids,
        expense_ids,
        fees,
        competence_month: draft.competence_month,
        public_body_payer: draft.public_body_payer,
        client_is_company: draft.client_is_company,
        client_is_simples_nacional: draft.client_is_simples_nacional,
        free_text: draft.free_text,
        created_by: draft.created_by,
    };
    db::transaction(async |tx| create_draft_tx(tx, req).await).await
}

/// Something must be billed, the competence must be a month and the free text, if any, 1-255 characters.
fn validate_draft_input(draft: &NewDraft<'_>) -> laravel::Result<()> {
    let empty = draft.time_entry_ids.is_empty() && draft.case_expense_ids.is_empty() && draft.fees.is_empty();
    if empty
        || !valid_month(draft.competence_month)
        || draft
            .free_text
            .is_some_and(|text| text.trim().is_empty() || text.chars().count() > 255)
    {
        return Err(field_error(
            "time_entry_ids",
            "Selecione atividades aprovadas e informe a competência.",
        ));
    }
    Ok(())
}

/// Returns the ids as a set, rejecting any duplicate with a field error.
fn unique_ids<T: Copy + Ord>(ids: &[T], field: &str, message: &str) -> laravel::Result<BTreeSet<T>> {
    let set = ids.iter().copied().collect::<BTreeSet<_>>();
    if set.len() != ids.len() {
        return Err(field_error(field, message));
    }
    Ok(set)
}

/// Loads `(is_company, is_anonymized)` for a firm client; returns 404 for missing or non-client contacts.
pub(super) async fn load_client_state_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    client_id: i64,
) -> laravel::Result<(bool, bool)> {
    let client = tx
        .query(
            "SELECT contact_type, is_company, anonymized_at IS NOT NULL
             FROM contacts WHERE firm_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(firm_id)
        .bind(client_id)
        .select_one_as::<(String, bool, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if client.0 != "client" {
        return Err(laravel::abort(404));
    }
    Ok((client.1, client.2))
}

/// Records whether the client is a company and/or Simples Nacional inside the caller's transaction.
async fn classify_client_tx(tx: &mut Transaction<'_>, req: &DraftRequest<'_>) -> laravel::Result<()> {
    if let Some(is_company) = req.client_is_company {
        let (_, anonymized) = load_client_state_tx(tx, req.firm_id, req.client_id).await?;
        if anonymized {
            return Err(laravel::abort(404));
        }
        tx.query(
            "UPDATE contacts SET is_company=$1, is_simples_nacional=CASE WHEN $1 THEN is_simples_nacional ELSE NULL END,
                updated_at=now()
             WHERE firm_id=$2 AND id=$3 AND contact_type='client' AND anonymized_at IS NULL",
        )
        .bind(is_company)
        .bind(req.firm_id)
        .bind(req.client_id)
        .update()
        .await?;
        audit_contact_classification_tx(tx, req.firm_id, req.created_by, req.client_id, "company_type").await?;
    }
    if let Some(is_simples) = req.client_is_simples_nacional {
        set_client_simples_nacional_tx(tx, req.firm_id, req.client_id, is_simples, req.created_by).await?;
    }
    Ok(())
}

async fn set_client_simples_nacional_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    client_id: i64,
    is_simples_nacional: bool,
    actor_id: i64,
) -> laravel::Result<()> {
    let (is_company, anonymized) = load_client_state_tx(tx, firm_id, client_id).await?;
    if anonymized {
        return Err(laravel::abort(404));
    }
    if !is_company {
        return Err(field_error(
            "is_simples_nacional",
            "O regime Simples Nacional se aplica apenas a clientes pessoa jurídica.",
        ));
    }
    tx.query(
        "UPDATE contacts SET is_simples_nacional=$1, updated_at=now()
         WHERE firm_id=$2 AND id=$3 AND contact_type='client' AND anonymized_at IS NULL AND is_company=true",
    )
    .bind(is_simples_nacional)
    .bind(firm_id)
    .bind(client_id)
    .update()
    .await?;
    audit_contact_classification_tx(tx, firm_id, actor_id, client_id, "simples_nacional").await
}

/// Records whether a company client is optante pelo Simples Nacional (IN RFB 2.356/2026, art. 27).
pub async fn set_client_simples_nacional(
    firm_id: i64,
    client_id: i64,
    is_simples_nacional: bool,
    actor_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        set_client_simples_nacional_tx(tx, firm_id, client_id, is_simples_nacional, actor_id).await
    })
    .await
}

async fn create_draft_tx(tx: &mut Transaction<'_>, req: DraftRequest<'_>) -> laravel::Result<i64> {
    lock_firm(tx, req.firm_id).await?;
    let _ = load_client_state_tx(tx, req.firm_id, req.client_id).await?;
    let created_by_member = member_id(tx, req.firm_id, req.created_by).await?;
    classify_client_tx(tx, &req).await?;
    let encrypted_free_text = req.free_text.map(crypt::encrypt_string).transpose()?;
    let invoice_id = insert_draft_invoice(tx, &req, created_by_member, encrypted_free_text).await?;
    for id in req.time_ids {
        add_time_entry_item(tx, req.firm_id, req.client_id, invoice_id, id).await?;
    }
    for expense_id in req.expense_ids {
        add_expense_item(tx, req.firm_id, req.client_id, invoice_id, req.created_by, expense_id).await?;
    }
    for fee in req.fees {
        add_fee_item_tx(tx, (req.firm_id, req.client_id), invoice_id, fee, req.created_by).await?;
    }
    refresh_draft_total(tx, req.firm_id, invoice_id).await?;
    audit_tx(
        tx,
        req.firm_id,
        req.created_by,
        "finance.invoice.draft_created",
        invoice_id,
        json!({"kind":"invoice"}),
    )
    .await?;
    Ok(invoice_id)
}

async fn insert_draft_invoice(
    tx: &mut Transaction<'_>,
    req: &DraftRequest<'_>,
    created_by_member: i64,
    encrypted_free_text: Option<String>,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO invoices (firm_id,client_contact_id,competence_month,public_body_payer,free_text_encrypted,created_by)
             VALUES ($1,$2,$3::date,$4,$5,$6) RETURNING id")
        .bind(req.firm_id).bind(req.client_id).bind(req.competence_month).bind(req.public_body_payer)
        .bind(encrypted_free_text).bind(created_by_member)
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))
}

/// Attaches one approved, billable time entry of the client to the draft.
async fn add_time_entry_item(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    client_id: i64,
    invoice_id: i64,
    time_entry_id: i64,
) -> laravel::Result<()> {
    // Resolve each supplied id independently so a foreign or hidden case cannot be inferred from validation.
    let row = tx.query(
        "SELECT te.legal_case_id,lc.contact_id,te.minutes,te.rate_cents_snapshot
                 FROM time_entries te JOIN legal_cases lc ON lc.firm_id=te.firm_id AND lc.id=te.legal_case_id
                 WHERE te.firm_id=$1 AND te.id=$2 AND te.status='aprovado' AND te.billable AND te.invoice_id IS NULL FOR UPDATE OF te")
        .bind(firm_id).bind(time_entry_id).select_one_as::<(i64,Option<i64>,i32,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
    if row.1 != Some(client_id) {
        return Err(laravel::abort(404));
    }
    let rate = row.3.ok_or_else(|| laravel::abort(422))?;
    let amount = crate::services::timesheets::amount_cents(rate, row.2).ok_or_else(|| laravel::abort(422))?;
    let encrypted = crypt::encrypt_string(GENERIC_SERVICE)?;
    tx.query("INSERT INTO invoice_items (firm_id,invoice_id,kind,time_entry_id,description,quantity_minutes,amount_cents,reservation_active)
                VALUES ($1,$2,'tempo',$3,$4,$5,$6,true)")
        .bind(firm_id).bind(invoice_id).bind(time_entry_id).bind(encrypted).bind(row.2).bind(amount).insert().await?;
    tx.query(
        "UPDATE time_entries SET invoice_id=$1 WHERE firm_id=$2 AND id=$3 AND status='aprovado' AND invoice_id IS NULL",
    )
    .bind(invoice_id)
    .bind(firm_id)
    .bind(time_entry_id)
    .update()
    .await?;
    Ok(())
}

/// Attaches one reimbursable case expense to the draft and adds its item and audit entry.
async fn add_expense_item(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    client_id: i64,
    invoice_id: i64,
    created_by: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    let outstanding = check_expense_reimbursable(tx, firm_id, client_id, expense_id).await?;
    attach_expense_to_invoice(tx, firm_id, invoice_id, expense_id).await?;
    let encrypted = crypt::encrypt_string("Reembolso de despesas")?;
    let item_id = tx.query("INSERT INTO invoice_items(firm_id,invoice_id,kind,case_expense_id,description,amount_cents,legal_case_id_snapshot,case_number_snapshot)
                SELECT $1,$2,'despesa',$3,$4::text,$5,e.legal_case_id,
                    CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END
                FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                WHERE e.firm_id=$1 AND e.id=$3 RETURNING id")
        .bind(firm_id).bind(invoice_id).bind(expense_id).bind(encrypted).bind(outstanding)
        .scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
    audit_tx(
        tx,
        firm_id,
        created_by,
        "finance.invoice.item_added",
        invoice_id,
        json!({"kind":"despesa","item_id":item_id}),
    )
    .await?;
    Ok(())
}

/// Locks the expense and checks it belongs to the client and is reimbursable; returns its outstanding cents.
async fn check_expense_reimbursable(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    client_id: i64,
    expense_id: i64,
) -> laravel::Result<i64> {
    let (_case_id, contact, outstanding, invoice, status, funding, reimbursable, has_receipt, has_link, statement_linked) = tx.query("SELECT e.legal_case_id,lc.contact_id,
                case_expense_outstanding_cents(e.firm_id,e.id),
                e.invoice_id,e.status,e.funding_state,e.reimbursable,
                EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id),
                EXISTS(SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active),
                e.client_fund_statement_id IS NOT NULL
                FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                WHERE e.firm_id=$1 AND e.id=$2 FOR UPDATE OF e")
        .bind(firm_id).bind(expense_id)
        .select_one_as::<(i64,Option<i64>,i64,Option<i64>,String,String,bool,bool,bool,bool)>()
        .await?.ok_or_else(|| laravel::abort(404))?;
    if contact != Some(client_id) {
        return Err(laravel::abort(404));
    }
    if invoice.is_some()
        || status != "registrada"
        || funding != "adiantada_escritorio_pendente"
        || !reimbursable
        || !has_receipt
        || has_link
        || statement_linked
        || outstanding <= 0
    {
        return Err(field_error(
            "expense_ids",
            "Selecione despesas reembolsáveis com comprovante disponível.",
        ));
    }
    Ok(outstanding)
}

/// Points the expense at the draft invoice while the case-expense invoice guard is switched on.
pub(super) async fn attach_expense_to_invoice(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    tx.query("SELECT set_config('actaz.case_expense_invoice','on',true)")
        .statement()
        .await?;
    tx.query("UPDATE case_expenses SET invoice_id=$1 WHERE firm_id=$2 AND id=$3 AND invoice_id IS NULL")
        .bind(invoice_id)
        .bind(firm_id)
        .bind(expense_id)
        .update()
        .await?;
    tx.query("SELECT set_config('actaz.case_expense_invoice','off',true)")
        .statement()
        .await?;
    Ok(())
}
