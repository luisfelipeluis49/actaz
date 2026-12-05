//! Client funds, pass-on deadlines, and immutable accounting statements (#134).
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::time::ToSpan;
use laravel::time::civil::{Date, Weekday};
use serde::Serialize;
use serde_json::json;

use crate::services::{case_expenses, case_fees, finance};
use crate::support::deadlines::{CourtRef, NationalCalendar, NonWorkingDays, NonWorkingKind};

#[derive(Debug, Serialize, FromRow)]
pub struct ClientFundReceipt {
    pub id: i64,
    pub contact_id: i64,
    pub client_name: String,
    pub legal_case_id: Option<i64>,
    pub case_reference: Option<String>,
    pub origin: String,
    pub gross_cents: String,
    pub balance_cents: String,
    pub cleared_on: String,
    pub description: String,
    pub warning_on: String,
    pub critical_on: String,
    pub deadline_status: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct ClientFundBalance {
    pub contact_id: i64,
    pub client_name: String,
    pub balance_cents: String,
    pub receipt_count: i64,
}

/// Open client-fund liability split by client and case for bookkeeping views.
#[derive(Debug, Serialize, FromRow)]
pub struct ClientFundSubledgerBalance {
    #[serde(skip_serializing)]
    pub contact_id: Option<i64>,
    pub client_name: String,
    #[serde(skip_serializing)]
    pub legal_case_id: Option<i64>,
    #[serde(skip_serializing)]
    pub sealed: bool,
    pub case_reference: Option<String>,
    pub receipt_count: i64,
    pub balance_cents: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct ClientFundStatementRow {
    pub id: i64,
    pub year: i16,
    pub number: i64,
    pub contact_id: i64,
    pub client_name: String,
    pub gross_cents: String,
    pub fees_cents: String,
    pub expenses_cents: String,
    pub tax_cents: String,
    pub net_cents: String,
    pub transferred_on: String,
    pub proof_reference: String,
    pub tax_description: Option<String>,
    pub reversed: bool,
}

#[derive(Debug, Serialize)]
pub struct ClientFundStatementDetail {
    pub statement: ClientFundStatementRow,
    pub items: Vec<StatementItemRow>,
}

#[derive(Debug, Serialize)]
pub struct FeeAuthorizationRow {
    pub id: i64,
    pub contact_id: i64,
    pub client_name: String,
    pub legal_case_id: Option<i64>,
    pub kind: String,
    pub document_reference: String,
    pub clause: Option<String>,
    pub signed_on: Option<String>,
    pub revoked: bool,
}

#[derive(Debug, Serialize, FromRow)]
pub struct StatementItemRow {
    pub receipt_id: i64,
    pub origin: String,
    pub cleared_on: String,
    pub legal_case_id: Option<i64>,
    pub case_reference: Option<String>,
    pub gross_cents: String,
    pub fee_cents: String,
    pub expense_cents: String,
    pub tax_cents: String,
    pub net_cents: String,
    pub authorization_kind: Option<String>,
    pub authorization_reference: Option<String>,
    pub authorization_clause: Option<String>,
    pub authorization_signed_on: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct StatementExpenseRow {
    pub expense_id: i64,
    pub amount_cents: String,
    pub legal_case_id: i64,
    pub case_reference: Option<String>,
    pub category_name: String,
    pub description: String,
    pub incurred_on: String,
    pub proof_reference: Option<String>,
}

pub struct NewReceipt<'a> {
    pub contact_id: i64,
    pub legal_case_id: Option<i64>,
    pub origin: &'a str,
    pub gross_cents: i64,
    pub cleared_on: &'a str,
    pub description: &'a str,
    pub account_id: i64,
    pub created_by: i64,
    pub audit_user_id: i64,
}

pub struct NewStatement<'a> {
    pub receipt_ids: &'a [i64],
    pub fee_cents: i64,
    pub authorization_id: Option<i64>,
    pub expense_ids: &'a [i64],
    pub tax_cents: i64,
    pub tax_description: Option<&'a str>,
    pub holding_account_id: i64,
    pub firm_account_id: i64,
    pub destination_account_id: i64,
    pub transferred_on: &'a str,
    pub proof_reference: &'a str,
    pub created_by: i64,
    pub audit_user_id: i64,
}

pub struct NewReversal<'a> {
    pub reversed_on: &'a str,
    pub reason: &'a str,
    pub created_by: i64,
    pub audit_user_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassOnDeadline {
    pub warning_on: Date,
    pub critical_on: Date,
}

#[derive(FromRow)]
struct ReceiptSnapshot {
    id: i64,
    contact_id: i64,
    legal_case_id: Option<i64>,
    account_id: i64,
    origin: String,
    cleared_on: String,
    remaining_cents: i64,
}

#[derive(FromRow)]
struct ExpenseSnapshot {
    id: i64,
    legal_case_id: i64,
    title_id: Option<i64>,
    amount_cents: i64,
    competence_month: String,
    status: String,
    funding_state: String,
}

#[derive(FromRow)]
struct FeeTitleSnapshot {
    id: i64,
    outstanding_cents: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct FeeRetentionTitleChoice {
    pub id: i64,
    pub contact_id: i64,
    pub legal_case_id: Option<i64>,
    pub outstanding_cents: String,
}

/// The first two and fifth business days after client money clears (rule 6).
pub fn pass_on_deadline(cleared_on: Date) -> PassOnDeadline {
    PassOnDeadline {
        warning_on: add_national_business_days(cleared_on, 2),
        critical_on: add_national_business_days(cleared_on, 5),
    }
}

pub fn national_business_day(date: Date) -> bool {
    !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday)
        && !NationalCalendar
            .non_working_reason(&CourtRef::unknown(), date)
            .is_some_and(|reason| reason.kind == NonWorkingKind::Holiday)
}

fn add_national_business_days(mut date: Date, count: u8) -> Date {
    let mut added = 0;
    while added < count {
        date = date
            .checked_add(1.day())
            .expect("pass-on date stays within the calendar");
        if national_business_day(date) {
            added += 1;
        }
    }
    date
}

pub async fn create_receipt(firm_id: i64, input: NewReceipt<'_>) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        create_receipt_tx(tx, firm_id, input).await
    })
    .await
}

pub(crate) async fn create_receipt_tx(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    input: NewReceipt<'_>,
) -> laravel::Result<i64> {
    validate_receipt(&input)?;
    let description = crypt::encrypt_string(input.description.trim())?;
    let client_type = tx
        .query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(input.contact_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if client_type != "client" {
        return Err(field_error("contact_id", "Selecione um cliente ativo."));
    }
    if let Some(case_id) = input.legal_case_id {
        let case_contact = tx
            .query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR SHARE")
            .bind(firm_id)
            .bind(case_id)
            .scalar::<Option<i64>>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if case_contact != Some(input.contact_id) {
            return Err(field_error(
                "legal_case_id",
                "O processo deve pertencer ao cliente selecionado.",
            ));
        }
    }
    let category_id = tx
        .query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='valores_terceiros' AND nature='passivo_terceiros' AND active FOR SHARE")
        .bind(firm_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let entry_id = finance::create_entry_tx(
        tx,
        firm_id,
        finance::NewEntry {
            account_id: input.account_id,
            category_id,
            amount_cents: input.gross_cents,
            direction: "entrada",
            occurred_on: input.cleared_on,
            competence_month: &format!("{}-01", &input.cleared_on[..7]),
            description: "Recebimento de valores de terceiros",
            contact_id: Some(input.contact_id),
            legal_case_id: input.legal_case_id,
            created_by: input.created_by,
            audit_user_id: input.audit_user_id,
        },
    )
    .await?;
    let id = tx
        .query("INSERT INTO client_fund_receipts(firm_id,contact_id,legal_case_id,origin,gross_cents,cleared_on,description_encrypted,account_id,entry_id,created_by) VALUES($1,$2,$3,$4,$5,$6::date,$7,$8,$9,$10) RETURNING id")
        .bind(firm_id)
        .bind(input.contact_id)
        .bind(input.legal_case_id)
        .bind(input.origin)
        .bind(input.gross_cents)
        .bind(input.cleared_on)
        .bind(description)
        .bind(input.account_id)
        .bind(entry_id)
        .bind(input.created_by)
        .insert_returning_id()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    audit(
        tx,
        firm_id,
        input.audit_user_id,
        "finance.client_fund.received",
        "ClientFundReceipt",
        id,
        json!({"kind":input.origin}),
    )
    .await?;
    Ok(id)
}

pub async fn receipts(firm_id: i64) -> laravel::Result<Vec<ClientFundReceipt>> {
    db::query!(
        "SELECT r.id,r.contact_id,c.name AS client_name,r.legal_case_id,
            CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE lc.case_number END AS case_reference,
            r.origin,r.gross_cents::text AS gross_cents,
            CASE WHEN EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id) THEN '0'
              ELSE (r.gross_cents-COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i
                JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
                  AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0))::text END AS balance_cents,
            r.cleared_on::text AS cleared_on,r.description_encrypted AS description
         FROM client_fund_receipts r JOIN contacts c ON c.firm_id=r.firm_id AND c.id=r.contact_id
         LEFT JOIN legal_cases lc ON lc.firm_id=r.firm_id AND lc.id=r.legal_case_id
         WHERE r.firm_id={firm_id} ORDER BY r.cleared_on,r.id"
    )
    .select_as::<StoredReceipt>()
    .await?
    .into_iter()
    .map(|row| {
        let date = row.cleared_on.parse::<Date>().map_err(|_| laravel::abort(500))?;
        let deadline = pass_on_deadline(date);
        let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
        let balance = row.balance_cents.parse::<i64>().unwrap_or(0);
        let deadline_status = if balance == 0 {
            "repassado"
        } else if today >= deadline.critical_on {
            "critico"
        } else if today >= deadline.warning_on {
            "atencao"
        } else {
            "no_prazo"
        };
        Ok(ClientFundReceipt {
            id: row.id,
            contact_id: row.contact_id,
            client_name: row.client_name,
            legal_case_id: row.legal_case_id,
            case_reference: row.case_reference,
            origin: row.origin,
            gross_cents: row.gross_cents,
            balance_cents: row.balance_cents,
            cleared_on: row.cleared_on,
            description: row.description.as_str().to_owned(),
            warning_on: deadline.warning_on.to_string(),
            critical_on: deadline.critical_on.to_string(),
            deadline_status: deadline_status.to_owned(),
        })
    })
    .collect::<laravel::Result<Vec<_>>>()
}

#[derive(FromRow)]
struct StoredReceipt {
    id: i64,
    contact_id: i64,
    client_name: String,
    legal_case_id: Option<i64>,
    case_reference: Option<String>,
    origin: String,
    gross_cents: String,
    balance_cents: String,
    cleared_on: String,
    description: Encrypted<String>,
}

/// Per-client subledger used by finance pages and the bookkeeping export (#50).
pub async fn client_fund_balances(firm_id: i64) -> laravel::Result<Vec<ClientFundBalance>> {
    db::query!(
        "SELECT c.id AS contact_id,c.name AS client_name,
            (COALESCE(sum(CASE WHEN rr.receipt_id IS NULL THEN r.gross_cents ELSE 0 END),0)-COALESCE(sum(x.consumed_cents),0))::text AS balance_cents,
            count(DISTINCT r.id) FILTER (WHERE rr.receipt_id IS NULL)::bigint AS receipt_count
         FROM contacts c LEFT JOIN client_fund_receipts r ON r.firm_id=c.firm_id AND r.contact_id=c.id
         LEFT JOIN client_fund_receipt_reversals rr ON rr.firm_id=r.firm_id AND rr.receipt_id=r.id
         LEFT JOIN LATERAL (SELECT sum(i.gross_cents) AS consumed_cents FROM client_fund_statement_items i
            JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
            WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
              AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)) x ON TRUE
         WHERE c.firm_id={firm_id} AND c.contact_type='client' GROUP BY c.id,c.name
         HAVING COALESCE(sum(CASE WHEN rr.receipt_id IS NULL THEN r.gross_cents ELSE 0 END),0)-COALESCE(sum(x.consumed_cents),0) <> 0 ORDER BY c.name,c.id"
    )
    .select_as::<ClientFundBalance>()
    .await
}

pub async fn open_fee_retention_titles(firm_id: i64) -> laravel::Result<Vec<FeeRetentionTitleChoice>> {
    db::query!("SELECT t.id,l.contact_id,l.legal_case_id,
        (t.amount_cents-COALESCE((SELECT sum(s.principal_cents) FROM finance_title_settlements s
            WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL),0))::text AS outstanding_cents
        FROM finance_titles t JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
        WHERE t.firm_id={firm_id} AND t.kind='receber' AND t.status IN ('aberto','parcial')
          AND (EXISTS(SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.status='emitida')
               OR EXISTS(SELECT 1 FROM case_fee_event_titles ft WHERE ft.firm_id=t.firm_id AND ft.finance_title_id=t.id))
        ORDER BY t.id")
        .select_as::<FeeRetentionTitleChoice>().await
}

/// Current open liability grouped by client and linked case. Reversed receipts and statements do not contribute.
pub async fn client_fund_subledger(firm_id: i64) -> laravel::Result<Vec<ClientFundSubledgerBalance>> {
    db::query!(
        "SELECT c.id AS contact_id,c.name AS client_name,r.legal_case_id,COALESCE(lc.is_sealed,false) AS sealed,
            CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
            count(DISTINCT r.id) FILTER (WHERE rr.receipt_id IS NULL AND r.gross_cents-COALESCE(x.consumed_cents,0)>0)::bigint AS receipt_count,
            sum(CASE WHEN rr.receipt_id IS NULL THEN r.gross_cents-COALESCE(x.consumed_cents,0) ELSE 0 END)::text AS balance_cents
         FROM client_fund_receipts r
         JOIN contacts c ON c.firm_id=r.firm_id AND c.id=r.contact_id
         LEFT JOIN legal_cases lc ON lc.firm_id=r.firm_id AND lc.id=r.legal_case_id
         LEFT JOIN client_fund_receipt_reversals rr ON rr.firm_id=r.firm_id AND rr.receipt_id=r.id
         LEFT JOIN LATERAL (
            SELECT sum(i.gross_cents) AS consumed_cents FROM client_fund_statement_items i
            JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
            WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
              AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)
         ) x ON TRUE
         WHERE r.firm_id={firm_id}
         GROUP BY c.id,c.name,r.legal_case_id,lc.is_sealed,lc.case_number,lc.title
         HAVING sum(CASE WHEN rr.receipt_id IS NULL THEN r.gross_cents-COALESCE(x.consumed_cents,0) ELSE 0 END)<>0
         ORDER BY c.name,c.id,r.legal_case_id"
    )
    .select_as::<ClientFundSubledgerBalance>()
    .await
}

// Keep the authorization's individually auditable fields explicit at this boundary.
#[allow(clippy::too_many_arguments)]
pub async fn create_fee_authorization(
    firm_id: i64,
    contact_id: i64,
    legal_case_id: Option<i64>,
    kind: &str,
    document_reference: &str,
    clause: Option<&str>,
    signed_on: Option<&str>,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    let clause = clause.map(str::trim);
    if document_reference.trim().is_empty()
        || document_reference.chars().count() > 160
        || !matches!(kind, "clausula_contratual" | "autorizacao_especial")
        || (kind == "clausula_contratual"
            && clause.is_none_or(|text| text.is_empty() || text.chars().count() > 500 || signed_on.is_some()))
        || (kind == "autorizacao_especial"
            && (clause.is_some() || signed_on.and_then(|d| d.parse::<Date>().ok()).is_none()))
    {
        return Err(field_error(
            "authorization",
            "Confira a autorização e os dados do documento.",
        ));
    }
    let encrypted = clause.map(crypt::encrypt_string).transpose()?;
    let encrypted_reference = crypt::encrypt_string(document_reference.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        ensure_client(tx, firm_id, contact_id).await?;
        if let Some(case_id) = legal_case_id {
            ensure_case_client(tx, firm_id, case_id, contact_id).await?;
        }
        let id = tx.query("INSERT INTO fee_retention_authorizations(firm_id,contact_id,legal_case_id,kind,document_reference_encrypted,clause_encrypted,signed_on,created_by) VALUES($1,$2,$3,$4,$5,$6,$7::date,$8) RETURNING id")
            .bind(firm_id).bind(contact_id).bind(legal_case_id).bind(kind).bind(encrypted_reference).bind(encrypted).bind(signed_on).bind(created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        audit(tx,firm_id,audit_user_id,"finance.client_fund.authorization.created","FeeRetentionAuthorization",id,json!({"kind":kind})).await?;
        Ok(id)
    }).await
}

pub async fn revoke_fee_authorization(firm_id: i64, id: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx,firm_id).await?;
        let kind = tx.query("SELECT kind FROM fee_retention_authorizations WHERE firm_id=$1 AND id=$2 AND revoked_at IS NULL FOR UPDATE")
            .bind(firm_id).bind(id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        tx.query("UPDATE fee_retention_authorizations SET revoked_at=now() WHERE firm_id=$1 AND id=$2").bind(firm_id).bind(id).update().await?;
        audit(tx,firm_id,audit_user_id,"finance.client_fund.authorization.revoked","FeeRetentionAuthorization",id,json!({"kind":kind})).await?;
        Ok(())
    }).await
}

pub async fn create_statement(firm_id: i64, input: NewStatement<'_>) -> laravel::Result<i64> {
    create_statement_with_basis(firm_id, input, None, &[], false).await
}

pub async fn create_statement_with_fee_titles(
    firm_id: i64,
    input: NewStatement<'_>,
    fee_title_ids: &[i64],
) -> laravel::Result<i64> {
    create_statement_with_basis(firm_id, input, None, fee_title_ids, false).await
}

pub async fn create_statement_confirmed_free_standing(
    firm_id: i64,
    input: NewStatement<'_>,
    confirmed: bool,
) -> laravel::Result<i64> {
    create_statement_with_basis(firm_id, input, None, &[], confirmed).await
}

pub async fn create_statement_with_case_fee_agreement(
    firm_id: i64,
    agreement_id: i64,
    input: NewStatement<'_>,
) -> laravel::Result<i64> {
    create_statement_with_case_fee_agreement_and_titles(firm_id, agreement_id, input, &[], false).await
}

pub async fn create_statement_with_case_fee_agreement_and_titles(
    firm_id: i64,
    agreement_id: i64,
    input: NewStatement<'_>,
    fee_title_ids: &[i64],
    confirm_free_standing_fee_retention: bool,
) -> laravel::Result<i64> {
    let has_clause = case_fees::retention_clause(firm_id, agreement_id)
        .await?
        .is_some_and(|clause| !clause.trim().is_empty());
    if !has_clause {
        return Err(field_error(
            "case_fee_agreement_id",
            "O acordo não contém uma cláusula de retenção válida.",
        ));
    }
    create_statement_with_basis(
        firm_id,
        input,
        Some(agreement_id),
        fee_title_ids,
        confirm_free_standing_fee_retention,
    )
    .await
}

async fn create_statement_with_basis(
    firm_id: i64,
    input: NewStatement<'_>,
    retention_agreement_id: Option<i64>,
    fee_title_ids: &[i64],
    confirm_free_standing_fee_retention: bool,
) -> laravel::Result<i64> {
    if input.authorization_id.is_some() && retention_agreement_id.is_some() {
        return Err(field_error(
            "authorization_id",
            "Escolha uma única base para a retenção de honorários.",
        ));
    }
    if input.receipt_ids.is_empty()
        || input.receipt_ids.len() > 250
        || input.fee_cents < 0
        || input.tax_cents < 0
        || input.proof_reference.trim().is_empty()
        || input.proof_reference.chars().count() > 120
        || input.transferred_on.parse::<Date>().is_err()
        || input
            .tax_description
            .is_some_and(|text| text.trim().is_empty() || text.chars().count() > 160)
    {
        return Err(field_error("statement", "Confira os dados da prestação de contas."));
    }
    let mut receipt_ids = input.receipt_ids.to_vec();
    receipt_ids.sort_unstable();
    receipt_ids.dedup();
    if receipt_ids.len() != input.receipt_ids.len() {
        return Err(field_error(
            "receipt_ids",
            "Não repita recibos na mesma prestação de contas.",
        ));
    }
    let mut expense_ids = input.expense_ids.to_vec();
    expense_ids.sort_unstable();
    expense_ids.dedup();
    if expense_ids.len() != input.expense_ids.len() {
        return Err(field_error(
            "expense_ids",
            "Não repita despesas na mesma prestação de contas.",
        ));
    }
    let fee_title_ids_len = fee_title_ids.len();
    let mut fee_title_ids = fee_title_ids.to_vec();
    fee_title_ids.sort_unstable();
    fee_title_ids.dedup();
    if fee_title_ids.len() != fee_title_ids_len {
        return Err(field_error("fee_title_ids", "Não repita títulos na retenção."));
    }
    let tax_description = input
        .tax_description
        .map(str::trim)
        .map(crypt::encrypt_string)
        .transpose()?;
    let proof_reference = crypt::encrypt_string(input.proof_reference.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx,firm_id).await?;
        let mut receipts = Vec::new();
        for receipt_id in &receipt_ids {
            let row = tx.query("SELECT r.id,r.contact_id,r.legal_case_id,r.account_id,r.origin,r.cleared_on::text,
                (r.gross_cents-COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i
                    JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                    WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
                      AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0))::bigint AS remaining_cents
                FROM client_fund_receipts r WHERE r.firm_id=$1 AND r.id=$2 FOR UPDATE")
                .bind(firm_id).bind(receipt_id).select_one_as::<ReceiptSnapshot>().await?.ok_or_else(|| laravel::abort(404))?;
            if tx.query("SELECT EXISTS(SELECT 1 FROM client_fund_receipt_reversals WHERE firm_id=$1 AND receipt_id=$2)")
                .bind(firm_id).bind(receipt_id).scalar::<bool>().await?.unwrap_or(false) {
                return Err(field_error("receipt_ids", "Um recibo estornado não pode ser incluído em outra prestação."));
            }
            if row.remaining_cents <= 0 { return Err(field_error("receipt_ids", "Este recibo já foi totalmente repassado.")); }
            receipts.push(row);
        }
        let contact_id = receipts[0].contact_id;
        if receipts.iter().any(|r| r.contact_id != contact_id) { return Err(field_error("receipt_ids", "Selecione recibos de um único cliente.")); }
        if receipts.iter().any(|r| r.account_id != receipts[0].account_id)
            || input.holding_account_id != receipts[0].account_id
        {
            return Err(field_error("holding_account_id", "Os recibos devem pertencer à mesma conta que recebeu os depósitos."));
        }
        let mut expenses = Vec::new();
        for expense_id in &expense_ids {
            let row = tx.query("SELECT e.id,e.legal_case_id,l.title_id,
                case_expense_outstanding_cents(e.firm_id,e.id) AS amount_cents,
                date_trunc('month',e.incurred_on)::date::text AS competence_month,
                e.status,e.funding_state
                FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
                WHERE e.firm_id=$1 AND e.id=$2 AND lc.contact_id=$3 AND e.funding_state='adiantada_escritorio_pendente'
                  AND e.invoice_id IS NULL AND e.client_fund_statement_id IS NULL AND e.status IN ('registrada','em_reembolso') AND e.reimbursable
                  AND EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
                FOR UPDATE OF e")
                .bind(firm_id).bind(expense_id).bind(contact_id).select_one_as::<ExpenseSnapshot>().await?.ok_or_else(|| laravel::abort(404))?;
            if row.amount_cents <= 0 {
                return Err(field_error("expense_ids", "Esta despesa já foi integralmente reembolsada."));
            }
            if let Some(title_id) = row.title_id {
                let linked = tx.query("SELECT expense_id FROM case_expense_title_links WHERE firm_id=$1 AND title_id=$2 AND active ORDER BY expense_id")
                    .bind(firm_id).bind(title_id).select_as::<(i64,)>().await?;
                if linked.iter().any(|row| !expense_ids.contains(&row.0)) {
                    return Err(field_error("expense_ids", "Selecione todas as despesas vinculadas ao mesmo título de reembolso."));
                }
            }
            expenses.push(row);
        }
        let gross_cents = receipts.iter().try_fold(0_i64, |total,r| total.checked_add(r.remaining_cents)).ok_or_else(|| field_error("receipt_ids", "O saldo excede o limite permitido."))?;
        let expenses_cents = expenses.iter().try_fold(0_i64, |total,e| total.checked_add(e.amount_cents)).ok_or_else(|| field_error("expense_ids", "O total excede o limite permitido."))?;
        let net_cents = gross_cents.checked_sub(input.fee_cents).and_then(|n| n.checked_sub(expenses_cents)).and_then(|n| n.checked_sub(input.tax_cents)).filter(|n| *n >= 0)
            .ok_or_else(|| field_error("net_cents", "O valor líquido não pode ser negativo."))?;
        let fee_titles = if input.fee_cents > 0 {
            let legal_case_id = receipts[0].legal_case_id;
            if receipts.iter().any(|receipt| receipt.legal_case_id != legal_case_id) {
                return Err(field_error("fee_title_ids", "A retenção de honorários exige recibos do mesmo processo."));
            }
            if fee_title_ids.is_empty() {
                let has_open_fee_title = tx.query("SELECT EXISTS(
                    SELECT 1 FROM finance_titles t JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                    WHERE t.firm_id=$1 AND l.contact_id=$2
                      AND (l.legal_case_id IS NOT DISTINCT FROM $3 OR (l.legal_case_id IS NULL AND $3 IS NOT NULL AND EXISTS(
                            SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                            LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                            LEFT JOIN case_expenses ce ON ce.firm_id=ii.firm_id AND ce.id=ii.case_expense_id
                            WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.client_contact_id=$2 AND i.status='emitida'
                              AND (te.legal_case_id=$3 OR ce.legal_case_id=$3))))
                      AND t.kind='receber' AND t.status IN ('aberto','parcial')
                      AND (EXISTS(SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.status='emitida')
                           OR EXISTS(SELECT 1 FROM case_fee_event_titles ft WHERE ft.firm_id=t.firm_id AND ft.finance_title_id=t.id)))")
                    .bind(firm_id).bind(contact_id).bind(legal_case_id).scalar::<bool>().await?.unwrap_or(false);
                if has_open_fee_title {
                    return Err(field_error("fee_title_ids", "Selecione os títulos de honorários em aberto para esta retenção."));
                }
                if !confirm_free_standing_fee_retention {
                    return Err(field_error("confirm_free_standing_fee_retention", "Confirme a retenção sem título em aberto."));
                }
                Vec::new()
            } else {
                let mut titles = Vec::new();
                for title_id in &fee_title_ids {
                    let title = tx.query("SELECT t.id,(t.amount_cents-COALESCE((SELECT sum(s.principal_cents) FROM finance_title_settlements s
                            WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL),0))::bigint AS outstanding_cents
                        FROM finance_titles t JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                        WHERE t.firm_id=$1 AND t.id=$2 AND l.contact_id=$3
                          AND (l.legal_case_id IS NOT DISTINCT FROM $4 OR (l.legal_case_id IS NULL AND $4 IS NOT NULL AND EXISTS(
                                SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                                LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                                LEFT JOIN case_expenses ce ON ce.firm_id=ii.firm_id AND ce.id=ii.case_expense_id
                                WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.client_contact_id=$3 AND i.status='emitida'
                                  AND (te.legal_case_id=$4 OR ce.legal_case_id=$4))))
                          AND t.kind='receber' AND t.status IN ('aberto','parcial')
                          AND (EXISTS(SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.status='emitida')
                               OR EXISTS(SELECT 1 FROM case_fee_event_titles ft WHERE ft.firm_id=t.firm_id AND ft.finance_title_id=t.id))")
                        .bind(firm_id).bind(title_id).bind(contact_id).bind(legal_case_id)
                        .select_one_as::<FeeTitleSnapshot>().await?.ok_or_else(|| laravel::abort(404))?;
                    if title.outstanding_cents <= 0 {
                        return Err(field_error("fee_title_ids", "Selecione títulos com saldo em aberto."));
                    }
                    titles.push(title);
                }
                let selected_balance = titles.iter().try_fold(0_i64, |total, title| total.checked_add(title.outstanding_cents))
                    .ok_or_else(|| field_error("fee_title_ids", "O saldo dos títulos excede o limite permitido."))?;
                if input.fee_cents > selected_balance {
                    return Err(field_error("fee_cents", "A retenção não pode exceder o saldo aberto dos títulos selecionados."));
                }
                titles
            }
        } else {
            if !fee_title_ids.is_empty() {
                return Err(field_error("fee_title_ids", "Selecione títulos somente quando houver retenção de honorários."));
            }
            Vec::new()
        };
        if input.fee_cents > 0 {
            match (input.authorization_id, retention_agreement_id) {
                (Some(authorization_id), None) => {
                    let authorization = tx.query("SELECT contact_id,legal_case_id,
                            (revoked_at IS NOT NULL AND (revoked_at AT TIME ZONE 'America/Sao_Paulo')::date <= $3::date),kind,signed_on::text
                        FROM fee_retention_authorizations WHERE firm_id=$1 AND id=$2 FOR SHARE")
                        .bind(firm_id).bind(authorization_id).bind(input.transferred_on)
                        .select_one_as::<(i64,Option<i64>,bool,String,Option<String>)>().await?.ok_or_else(|| laravel::abort(404))?;
                    let signed_after_transfer = authorization.3 == "autorizacao_especial"
                        && authorization.4.as_deref().is_some_and(|signed_on| signed_on > input.transferred_on);
                    if authorization.0 != contact_id || authorization.2 || signed_after_transfer || receipts.iter().any(|r| authorization.1.is_some_and(|case_id| r.legal_case_id != Some(case_id))) {
                        return Err(field_error("authorization_id", "A autorização está revogada ou não corresponde ao cliente e processo."));
                    }
                }
                (None, Some(agreement_id)) => {
                    let agreement = tx.query("SELECT a.legal_case_id,COALESCE(a.client_contact_id,lc.contact_id),a.retention_clause_encrypted IS NOT NULL,
                            a.effective_on <= $3::date AND NOT EXISTS(SELECT 1 FROM case_fee_agreements newer
                                WHERE newer.firm_id=a.firm_id AND newer.legal_case_id=a.legal_case_id
                                  AND newer.version>a.version AND newer.effective_on <= $3::date)
                        FROM case_fee_agreements a JOIN legal_cases lc ON lc.firm_id=a.firm_id AND lc.id=a.legal_case_id
                        WHERE a.firm_id=$1 AND a.id=$2 FOR SHARE OF a")
                        .bind(firm_id).bind(agreement_id).bind(input.transferred_on)
                        .select_one_as::<(i64,Option<i64>,bool,bool)>().await?
                        .ok_or_else(|| laravel::abort(404))?;
                    if agreement.1 != Some(contact_id)
                        || !agreement.2
                        || !agreement.3
                        || receipts.iter().any(|receipt| receipt.legal_case_id != Some(agreement.0))
                    {
                        return Err(field_error(
                            "case_fee_agreement_id",
                            "O acordo ou os recibos não correspondem ao cliente e processo selecionados.",
                        ));
                    }
                }
                _ => {
                    return Err(field_error(
                        "authorization_id",
                        "Registre uma autorização ou selecione um acordo com cláusula de retenção.",
                    ));
                }
            }
        }
        let statement_authorization_id = if input.fee_cents > 0 && retention_agreement_id.is_some() {
            None
        } else {
            input.authorization_id
        };
        let statement_fee_agreement_id = if input.fee_cents > 0 {
            retention_agreement_id
        } else {
            None
        };
        let year: i16 = input.transferred_on[..4].parse().map_err(|_| field_error("transferred_on", "Informe uma data válida."))?;
        let categories = tx.query("SELECT id,code FROM finance_categories WHERE firm_id=$1 AND code IN ('valores_terceiros','honorarios_contratuais','reembolso_despesas') AND active ORDER BY id FOR SHARE")
            .bind(firm_id).select_as::<(i64,String)>().await?;
        let liability = category(&categories,"valores_terceiros").ok_or_else(|| laravel::abort(404))?;
        let fees = category(&categories,"honorarios_contratuais").ok_or_else(|| laravel::abort(404))?;
        let reimbursements = category(&categories,"reembolso_despesas").ok_or_else(|| laravel::abort(404))?;
        let mut account_ids = vec![input.holding_account_id,input.firm_account_id,input.destination_account_id];
        account_ids.sort_unstable(); account_ids.dedup();
        for account_id in &account_ids {
            let active=tx.query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE").bind(firm_id).bind(account_id).scalar::<bool>().await?.ok_or_else(||laravel::abort(404))?;
            if !active { return Err(field_error("account_id", "Selecione contas financeiras ativas.")); }
        }
        tx.query("INSERT INTO client_fund_statement_counters(firm_id,year,next_number) VALUES($1,$2,1) ON CONFLICT(firm_id,year) DO NOTHING").bind(firm_id).bind(year).insert().await?;
        let number=tx.query("SELECT next_number FROM client_fund_statement_counters WHERE firm_id=$1 AND year=$2 FOR UPDATE").bind(firm_id).bind(year).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        tx.query("UPDATE client_fund_statement_counters SET next_number=next_number+1 WHERE firm_id=$1 AND year=$2").bind(firm_id).bind(year).update().await?;
        let statement_id=tx.query("INSERT INTO client_fund_statements(firm_id,contact_id,year,number,gross_cents,fees_cents,expenses_cents,tax_cents,net_cents,holding_account_id,destination_account_id,transferred_on,proof_reference_encrypted,tax_description_encrypted,created_by)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12::date,$13,$14,$15) RETURNING id")
            .bind(firm_id).bind(contact_id).bind(year).bind(number).bind(gross_cents).bind(input.fee_cents).bind(expenses_cents).bind(input.tax_cents).bind(net_cents)
            .bind(input.holding_account_id).bind(input.destination_account_id).bind(input.transferred_on).bind(proof_reference).bind(tax_description).bind(input.created_by)
            .insert_returning_id().await?.ok_or_else(||laravel::abort(500))?;
        let competence=format!("{}-01",&input.transferred_on[..7]);
        let mut fee_entry_id=None;
        if input.fee_cents > 0 && fee_titles.is_empty() {
            fee_entry_id=Some(finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:input.firm_account_id,category_id:fees,amount_cents:input.fee_cents,direction:"entrada",occurred_on:input.transferred_on,competence_month:&competence,description:"Honorários retidos conforme prestação de contas",contact_id:Some(contact_id),legal_case_id:None,created_by:input.created_by,audit_user_id:input.audit_user_id}).await?);
        }
        let mut settlement_plan = Vec::new();
        let mut fee_cents_left = input.fee_cents;
        for title in &fee_titles {
            if fee_cents_left == 0 { break; }
            let amount = title.outstanding_cents.min(fee_cents_left);
            settlement_plan.push((title.id, amount, None));
            fee_cents_left -= amount;
        }
        for expense in &expenses {
            if let Some(title_id) = expense.title_id {
                settlement_plan.push((title_id, expense.amount_cents, Some(expense.id)));
            }
        }
        settlement_plan.sort_by_key(|(title_id, _, expense_id)| (*title_id, expense_id.unwrap_or_default()));
        let mut expense_entries = Vec::new();
        for (title_id, amount, expense_id) in settlement_plan {
            // Statement retention may only partially settle an invoice-backed title. Queue any
            // provider charge cancellation in this transaction so a late payment is reconciled.
            crate::services::payments::cancel_title_charges_tx(tx, firm_id, title_id).await?;
            let entry_id = finance::settle_title_tx(tx, firm_id, title_id, finance::NewSettlement {
                account_id: input.firm_account_id, principal_cents: amount, acrescimo_cents: 0,
                desconto_cents: 0, paid_on: input.transferred_on, created_by: input.created_by,
                audit_user_id: input.audit_user_id,
            }).await?;
            if let Some(expense_id) = expense_id {
                expense_entries.push((expense_id, amount, entry_id));
            } else {
                let settlement_id = tx.query("SELECT id FROM finance_title_settlements WHERE firm_id=$1 AND entry_id=$2")
                    .bind(firm_id).bind(entry_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
                tx.query("INSERT INTO client_fund_statement_fee_settlements(firm_id,statement_id,title_id,settlement_id,amount_cents) VALUES($1,$2,$3,$4,$5)")
                    .bind(firm_id).bind(statement_id).bind(title_id).bind(settlement_id).bind(amount).insert().await?;
            }
        }
        for expense in &expenses {
            if expense.title_id.is_none() {
                let entry_id = finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:input.firm_account_id,category_id:reimbursements,amount_cents:expense.amount_cents,direction:"entrada",occurred_on:input.transferred_on,competence_month:&expense.competence_month,description:"Reembolso de despesa retido em prestação de contas",contact_id:Some(contact_id),legal_case_id:Some(expense.legal_case_id),created_by:input.created_by,audit_user_id:input.audit_user_id}).await?;
                case_expenses::settle_client_fund_expense_tx(tx,firm_id,expense.id).await?;
                expense_entries.push((expense.id, expense.amount_cents, entry_id));
            }
        }
        let mut fees_left=input.fee_cents; let mut expenses_left=expenses_cents; let mut tax_left=input.tax_cents;
        for receipt in &receipts {
            let gross=receipt.remaining_cents;
            let fee=gross.min(fees_left); fees_left-=fee;
            let expense=gross.saturating_sub(fee).min(expenses_left); expenses_left-=expense;
            let tax=gross.saturating_sub(fee).saturating_sub(expense).min(tax_left); tax_left-=tax;
            let net=gross-fee-expense-tax;
            let payout_entry_id=if net>0 { Some(finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:receipt.account_id,category_id:liability,amount_cents:net,direction:"saida",occurred_on:input.transferred_on,competence_month:&competence,description:"Repasse de valores ao cliente",contact_id:Some(contact_id),legal_case_id:None,created_by:input.created_by,audit_user_id:input.audit_user_id}).await?) } else { None };
            let fee_liability_entry_id=if fee>0 { Some(finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:receipt.account_id,category_id:liability,amount_cents:fee,direction:"saida",occurred_on:input.transferred_on,competence_month:&competence,description:"Retenção autorizada de honorários",contact_id:Some(contact_id),legal_case_id:None,created_by:input.created_by,audit_user_id:input.audit_user_id}).await?) } else { None };
            let expense_liability_entry_id=if expense>0 { Some(finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:receipt.account_id,category_id:liability,amount_cents:expense,direction:"saida",occurred_on:input.transferred_on,competence_month:&competence,description:"Retenção de reembolso de despesas",contact_id:Some(contact_id),legal_case_id:None,created_by:input.created_by,audit_user_id:input.audit_user_id}).await?) } else { None };
            let tax_liability_entry_id=if tax>0 { Some(finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:receipt.account_id,category_id:liability,amount_cents:tax,direction:"saida",occurred_on:input.transferred_on,competence_month:&competence,description:"Tributo retido na prestação de contas",contact_id:Some(contact_id),legal_case_id:None,created_by:input.created_by,audit_user_id:input.audit_user_id}).await?) } else { None };
            tx.query("INSERT INTO client_fund_statement_items(firm_id,statement_id,receipt_id,legal_case_id,origin,cleared_on,gross_cents,fee_cents,expense_cents,tax_cents,net_cents,authorization_id,case_fee_agreement_id,fee_entry_id,payout_entry_id,fee_liability_entry_id,expense_liability_entry_id,tax_liability_entry_id)
                VALUES($1,$2,$3,$4,$5,$6::date,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)")
                .bind(firm_id).bind(statement_id).bind(receipt.id).bind(receipt.legal_case_id).bind(&receipt.origin).bind(&receipt.cleared_on).bind(gross).bind(fee).bind(expense).bind(tax).bind(net)
                .bind(statement_authorization_id).bind(statement_fee_agreement_id).bind(fee_entry_id).bind(payout_entry_id).bind(fee_liability_entry_id).bind(expense_liability_entry_id).bind(tax_liability_entry_id).insert().await?;
        }
        for (expense_id,amount,entry_id) in &expense_entries {
            let expense = expenses.iter().find(|expense| expense.id == *expense_id).ok_or_else(||laravel::abort(500))?;
            tx.query("INSERT INTO client_fund_statement_expenses(firm_id,statement_id,expense_id,entry_id,amount_cents,previous_status,previous_funding_state)
                VALUES($1,$2,$3,$4,$5,$6,$7)")
                .bind(firm_id).bind(statement_id).bind(expense_id).bind(entry_id).bind(amount)
                .bind(&expense.status).bind(&expense.funding_state).insert().await?;
        }
        let remaining=tx.query("SELECT COALESCE(sum(r.gross_cents),0)-COALESCE(sum(x.used_cents),0) FROM client_fund_receipts r LEFT JOIN LATERAL (SELECT sum(i.gross_cents) used_cents FROM client_fund_statement_items i JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)) x ON TRUE WHERE r.firm_id=$1 AND r.contact_id=$2 AND NOT EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id)")
            .bind(firm_id).bind(contact_id).scalar::<i64>().await?.unwrap_or(0);
        if remaining == 0 { tx.query("DELETE FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2").bind(firm_id).bind(contact_id).delete().await?; }
        let metadata = if let Some(agreement_id) = statement_fee_agreement_id {
            json!({"kind":"prestacao_contas","receipt_ids":receipt_ids,"expense_ids":expense_ids,"fee_basis_kind":"case_fee_agreement","case_fee_agreement_id":agreement_id})
        } else {
            json!({"kind":"prestacao_contas","receipt_ids":receipt_ids,"expense_ids":expense_ids})
        };
        audit(tx,firm_id,input.audit_user_id,"finance.client_fund.statement.created","ClientFundStatement",statement_id,metadata).await?;
        Ok(statement_id)
    }).await
}

pub async fn reverse_statement(firm_id: i64, statement_id: i64, input: NewReversal<'_>) -> laravel::Result<()> {
    if input.reversed_on.parse::<Date>().is_err()
        || input.reason.trim().is_empty()
        || input.reason.chars().count() > 240
    {
        return Err(field_error(
            "reason",
            "Informe uma justificativa e uma data válidas para o estorno.",
        ));
    }
    let encrypted_reason = crypt::encrypt_string(input.reason.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let statement = tx.query("SELECT contact_id FROM client_fund_statements WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(statement_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        if tx.query("SELECT EXISTS(SELECT 1 FROM client_fund_statement_reversals WHERE firm_id=$1 AND statement_id=$2)")
            .bind(firm_id).bind(statement_id).scalar::<bool>().await?.unwrap_or(false) {
            return Err(field_error("statement_id", "Esta prestação de contas já foi estornada."));
        }
        let reversal_id = tx.query("INSERT INTO client_fund_statement_reversals(firm_id,statement_id,reversed_on,reason_encrypted,created_by)
            VALUES($1,$2,$3::date,$4,$5) RETURNING id")
            .bind(firm_id).bind(statement_id).bind(input.reversed_on).bind(encrypted_reason).bind(input.created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        let title_settlements = tx.query("SELECT DISTINCT s.id FROM finance_title_settlements s
            JOIN client_fund_statement_expenses e ON e.firm_id=s.firm_id AND e.entry_id=s.entry_id
            WHERE s.firm_id=$1 AND e.statement_id=$2 AND s.reversed_by_entry_id IS NULL
            UNION SELECT s.id FROM finance_title_settlements s JOIN client_fund_statement_fee_settlements f
              ON f.firm_id=s.firm_id AND f.settlement_id=s.id
            WHERE s.firm_id=$1 AND f.statement_id=$2 AND s.reversed_by_entry_id IS NULL ORDER BY id")
            .bind(firm_id).bind(statement_id).select_as::<(i64,)>().await?.into_iter().map(|row| row.0).collect::<Vec<_>>();
        let mut entry_ids = tx.query("SELECT payout_entry_id FROM client_fund_statement_items WHERE firm_id=$1 AND statement_id=$2 AND payout_entry_id IS NOT NULL
            UNION SELECT fee_entry_id FROM client_fund_statement_items WHERE firm_id=$1 AND statement_id=$2 AND fee_entry_id IS NOT NULL
            UNION SELECT fee_liability_entry_id FROM client_fund_statement_items WHERE firm_id=$1 AND statement_id=$2 AND fee_liability_entry_id IS NOT NULL
            UNION SELECT expense_liability_entry_id FROM client_fund_statement_items WHERE firm_id=$1 AND statement_id=$2 AND expense_liability_entry_id IS NOT NULL
            UNION SELECT tax_liability_entry_id FROM client_fund_statement_items WHERE firm_id=$1 AND statement_id=$2 AND tax_liability_entry_id IS NOT NULL
            UNION SELECT e.entry_id FROM client_fund_statement_expenses e WHERE e.firm_id=$1 AND e.statement_id=$2
              AND NOT EXISTS(SELECT 1 FROM finance_title_settlements s WHERE s.firm_id=e.firm_id AND s.entry_id=e.entry_id)")
            .bind(firm_id).bind(statement_id).select_as::<(i64,)>().await?.into_iter().map(|row| row.0).collect::<Vec<_>>();
        entry_ids.sort_unstable();
        entry_ids.dedup();
        tx.query("SET LOCAL actaz.client_fund_reversal = 'on'").statement().await?;
        for entry_id in entry_ids {
            finance::reverse_entry_tx_with_text(tx, firm_id, entry_id, finance::ReverseEntryText {
                reason: input.reason.trim(), description: "Estorno de prestação de contas de valores de terceiros",
            }, input.created_by, input.audit_user_id, input.reversed_on).await?;
        }
        for settlement_id in title_settlements {
            finance::undo_title_settlement_tx(tx, firm_id, settlement_id, input.created_by, input.audit_user_id, input.reversed_on).await?;
        }
        let standalone_expenses = tx.query("SELECT e.expense_id,e.previous_status,e.previous_funding_state
            FROM client_fund_statement_expenses e WHERE e.firm_id=$1 AND e.statement_id=$2
              AND NOT EXISTS(SELECT 1 FROM finance_title_settlements s WHERE s.firm_id=e.firm_id AND s.entry_id=e.entry_id)")
            .bind(firm_id).bind(statement_id).select_as::<(i64,String,String)>().await?;
        for (expense_id, previous_status, previous_funding_state) in standalone_expenses {
            case_expenses::restore_client_fund_expense_tx(tx, firm_id, expense_id, &previous_status, &previous_funding_state).await?;
        }
        tx.query("SET LOCAL actaz.client_fund_reversal = 'off'").statement().await?;
        audit(tx, firm_id, input.audit_user_id, "finance.client_fund.statement.reversed", "ClientFundStatement", statement_id,
            json!({"kind":"prestacao_contas_reversed","reversal_id":reversal_id})).await?;
        let _ = statement;
        Ok(())
    }).await
}

pub async fn reverse_receipt(firm_id: i64, receipt_id: i64, input: NewReversal<'_>) -> laravel::Result<()> {
    if input.reversed_on.parse::<Date>().is_err()
        || input.reason.trim().is_empty()
        || input.reason.chars().count() > 240
    {
        return Err(field_error(
            "reason",
            "Informe uma justificativa e uma data válidas para o estorno.",
        ));
    }
    let encrypted_reason = crypt::encrypt_string(input.reason.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        let receipt = tx.query("SELECT entry_id,contact_id FROM client_fund_receipts WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(receipt_id).select_one_as::<(i64,i64)>().await?.ok_or_else(|| laravel::abort(404))?;
        if tx.query("SELECT EXISTS(SELECT 1 FROM client_fund_receipt_reversals WHERE firm_id=$1 AND receipt_id=$2)")
            .bind(firm_id).bind(receipt_id).scalar::<bool>().await?.unwrap_or(false) {
            return Err(field_error("receipt_id", "Este recibo já foi estornado."));
        }
        let allocated = tx.query("SELECT COALESCE(sum(i.gross_cents),0) FROM client_fund_statement_items i
            JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
            WHERE i.firm_id=$1 AND i.receipt_id=$2
              AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)")
            .bind(firm_id).bind(receipt_id).scalar::<i64>().await?.unwrap_or(0);
        if allocated > 0 {
            return Err(field_error("receipt_id", "Estorne primeiro as prestações de contas vinculadas a este recibo."));
        }
        tx.query("SET LOCAL actaz.client_fund_reversal = 'on'").statement().await?;
        finance::reverse_entry_tx_with_text(tx, firm_id, receipt.0, finance::ReverseEntryText {
            reason: input.reason.trim(), description: "Estorno de recebimento de valores de terceiros",
        }, input.created_by, input.audit_user_id, input.reversed_on).await?;
        tx.query("SET LOCAL actaz.client_fund_reversal = 'off'").statement().await?;
        tx.query("INSERT INTO client_fund_receipt_reversals(firm_id,receipt_id,reversal_entry_id,reversed_on,reason_encrypted,created_by)
            SELECT $1,$2,e.id,$3::date,$4,$5 FROM finance_entries e WHERE e.firm_id=$1 AND e.reverses_entry_id=$6")
            .bind(firm_id).bind(receipt_id).bind(input.reversed_on).bind(encrypted_reason).bind(input.created_by).bind(receipt.0)
            .insert().await?;
        audit(tx, firm_id, input.audit_user_id, "finance.client_fund.receipt.reversed", "ClientFundReceipt", receipt_id,
            json!({"kind":"receipt_reversed"})).await?;
        let _ = receipt.1;
        Ok(())
    }).await
}

pub async fn statements(firm_id: i64) -> laravel::Result<Vec<ClientFundStatementRow>> {
    #[derive(FromRow)]
    struct StoredStatement {
        id: i64,
        year: i16,
        number: i64,
        contact_id: i64,
        client_name: String,
        gross_cents: String,
        fees_cents: String,
        expenses_cents: String,
        tax_cents: String,
        net_cents: String,
        transferred_on: String,
        proof_reference: Encrypted<String>,
        tax_description: Option<Encrypted<String>>,
        reversed: bool,
    }
    db::query!("SELECT s.id,s.year,s.number,s.contact_id,c.name AS client_name,s.gross_cents::text AS gross_cents,s.fees_cents::text AS fees_cents,s.expenses_cents::text AS expenses_cents,s.tax_cents::text AS tax_cents,s.net_cents::text AS net_cents,s.transferred_on::text AS transferred_on,s.proof_reference_encrypted AS proof_reference,s.tax_description_encrypted AS tax_description,
        EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id) AS reversed
        FROM client_fund_statements s JOIN contacts c ON c.firm_id=s.firm_id AND c.id=s.contact_id WHERE s.firm_id={firm_id} ORDER BY s.year DESC,s.number DESC")
        .select_as::<StoredStatement>().await?.into_iter().map(|row|Ok(ClientFundStatementRow {
            id:row.id,year:row.year,number:row.number,contact_id:row.contact_id,client_name:row.client_name,
            gross_cents:row.gross_cents,fees_cents:row.fees_cents,expenses_cents:row.expenses_cents,
            tax_cents:row.tax_cents,net_cents:row.net_cents,transferred_on:row.transferred_on,
            proof_reference:row.proof_reference.as_str().to_owned(),tax_description:row.tax_description.map(|value|value.as_str().to_owned()),reversed:row.reversed,
        })).collect::<laravel::Result<Vec<_>>>()
}

pub async fn statement(firm_id: i64, statement_id: i64) -> laravel::Result<Option<ClientFundStatementRow>> {
    Ok(statements(firm_id)
        .await?
        .into_iter()
        .find(|row| row.id == statement_id))
}

pub async fn fee_authorizations(firm_id: i64) -> laravel::Result<Vec<FeeAuthorizationRow>> {
    #[derive(FromRow)]
    struct StoredAuthorization {
        id: i64,
        contact_id: i64,
        client_name: String,
        legal_case_id: Option<i64>,
        kind: String,
        document_reference: Encrypted<String>,
        clause: Option<Encrypted<String>>,
        signed_on: Option<String>,
        revoked_at: Option<String>,
    }
    db::query!("SELECT a.id,a.contact_id,c.name AS client_name,a.legal_case_id,a.kind,a.document_reference_encrypted AS document_reference,a.clause_encrypted AS clause,a.signed_on::text AS signed_on,a.revoked_at::text AS revoked_at
        FROM fee_retention_authorizations a JOIN contacts c ON c.firm_id=a.firm_id AND c.id=a.contact_id WHERE a.firm_id={firm_id} ORDER BY a.created_at DESC,a.id DESC")
        .select_as::<StoredAuthorization>().await?.into_iter().map(|row| Ok(FeeAuthorizationRow {
            id:row.id,contact_id:row.contact_id,client_name:row.client_name,legal_case_id:row.legal_case_id,
            kind:row.kind,document_reference:row.document_reference.as_str().to_owned(),
            clause:row.clause.map(|value|value.as_str().to_owned()),signed_on:row.signed_on,revoked:row.revoked_at.is_some(),
        })).collect()
}

pub async fn statement_items(firm_id: i64, statement_id: i64) -> laravel::Result<Vec<StatementItemRow>> {
    #[derive(FromRow)]
    struct StoredItem {
        receipt_id: i64,
        origin: String,
        cleared_on: String,
        legal_case_id: Option<i64>,
        case_reference: Option<String>,
        gross_cents: String,
        fee_cents: String,
        expense_cents: String,
        tax_cents: String,
        net_cents: String,
        case_fee_agreement_id: Option<i64>,
        authorization_kind: Option<String>,
        authorization_reference: Option<Encrypted<String>>,
        authorization_clause: Option<Encrypted<String>>,
        authorization_signed_on: Option<String>,
    }
    let rows = db::query!(
        "SELECT i.receipt_id,i.origin,i.cleared_on::text AS cleared_on,i.legal_case_id,
        CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE lc.case_number END AS case_reference,
        i.gross_cents::text AS gross_cents,i.fee_cents::text AS fee_cents,i.expense_cents::text AS expense_cents,
        i.tax_cents::text AS tax_cents,i.net_cents::text AS net_cents,i.case_fee_agreement_id,
        a.kind AS authorization_kind,a.document_reference_encrypted AS authorization_reference,
        a.clause_encrypted AS authorization_clause,a.signed_on::text AS authorization_signed_on
        FROM client_fund_statement_items i LEFT JOIN legal_cases lc ON lc.firm_id=i.firm_id AND lc.id=i.legal_case_id
        LEFT JOIN fee_retention_authorizations a ON a.firm_id=i.firm_id AND a.id=i.authorization_id
        WHERE i.firm_id={firm_id} AND i.statement_id={statement_id} ORDER BY i.receipt_id"
    )
    .select_as::<StoredItem>()
    .await?
    .into_iter();
    let mut items = Vec::new();
    for row in rows {
        let (authorization_kind, authorization_reference, authorization_clause, authorization_signed_on) =
            if let Some(agreement_id) = row.case_fee_agreement_id {
                let agreement = case_fees::agreement(firm_id, agreement_id).await?;
                let clause = case_fees::retention_clause(firm_id, agreement_id).await?;
                (
                    Some("case_fee_agreement".to_owned()),
                    agreement.contract_reference,
                    clause,
                    agreement.contract_reference_date,
                )
            } else {
                (
                    row.authorization_kind,
                    row.authorization_reference.map(|value| value.as_str().to_owned()),
                    row.authorization_clause.map(|value| value.as_str().to_owned()),
                    row.authorization_signed_on,
                )
            };
        items.push(StatementItemRow {
            receipt_id: row.receipt_id,
            origin: row.origin,
            cleared_on: row.cleared_on,
            legal_case_id: row.legal_case_id,
            case_reference: row.case_reference,
            gross_cents: row.gross_cents,
            fee_cents: row.fee_cents,
            expense_cents: row.expense_cents,
            tax_cents: row.tax_cents,
            net_cents: row.net_cents,
            authorization_kind,
            authorization_reference,
            authorization_clause,
            authorization_signed_on,
        });
    }
    Ok(items)
}

pub async fn statement_expenses(firm_id: i64, statement_id: i64) -> laravel::Result<Vec<StatementExpenseRow>> {
    #[derive(FromRow)]
    struct StoredExpense {
        expense_id: i64,
        amount_cents: String,
        legal_case_id: i64,
        case_reference: Option<String>,
        category_name: String,
        description: Encrypted<String>,
        incurred_on: String,
        proof_reference: Option<Encrypted<String>>,
    }
    db::query!(
        "SELECT se.expense_id,se.amount_cents::text AS amount_cents,e.legal_case_id,
            CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE lc.case_number END AS case_reference,
            fc.name AS category_name,e.description_encrypted AS description,e.incurred_on::text AS incurred_on,
            proof.original_name_encrypted AS proof_reference
         FROM client_fund_statement_expenses se
         JOIN case_expenses e ON e.firm_id=se.firm_id AND e.id=se.expense_id
         JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
         JOIN finance_categories fc ON fc.firm_id=e.firm_id AND fc.id=e.category_id
         LEFT JOIN LATERAL (SELECT r.original_name_encrypted FROM case_expense_receipts r
            WHERE r.firm_id=e.firm_id AND r.expense_id=e.id ORDER BY r.id LIMIT 1) proof ON TRUE
         WHERE se.firm_id={firm_id} AND se.statement_id={statement_id} ORDER BY se.expense_id"
    )
    .select_as::<StoredExpense>()
    .await?
    .into_iter()
    .map(|row| {
        Ok(StatementExpenseRow {
            expense_id: row.expense_id,
            amount_cents: row.amount_cents,
            legal_case_id: row.legal_case_id,
            case_reference: row.case_reference,
            category_name: row.category_name,
            description: row.description.as_str().to_owned(),
            incurred_on: row.incurred_on,
            proof_reference: row.proof_reference.map(|value| value.as_str().to_owned()),
        })
    })
    .collect()
}

pub async fn bank_details(firm_id: i64, contact_id: i64) -> laravel::Result<Option<String>> {
    let value = db::query!(
        "SELECT details_encrypted FROM client_fund_bank_details WHERE firm_id={firm_id} AND contact_id={contact_id}"
    )
    .scalar::<Encrypted<String>>()
    .await?;
    Ok(value.map(|details| details.as_str().to_owned()))
}

pub async fn set_bank_details(firm_id: i64, contact_id: i64, details: &str, audit_user_id: i64) -> laravel::Result<()> {
    if details.trim().is_empty() || details.chars().count() > 500 {
        return Err(field_error(
            "bank_details",
            "Informe os dados bancários ou a chave PIX (até 500 caracteres).",
        ));
    }
    let encrypted = crypt::encrypt_string(details.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx,firm_id).await?; ensure_client(tx,firm_id,contact_id).await?;
        let balance=tx.query("SELECT COALESCE(sum(r.gross_cents) FILTER (WHERE rr.receipt_id IS NULL),0)-COALESCE(sum(x.used_cents),0)
            FROM client_fund_receipts r LEFT JOIN client_fund_receipt_reversals rr ON rr.firm_id=r.firm_id AND rr.receipt_id=r.id
            LEFT JOIN LATERAL (SELECT sum(i.gross_cents) used_cents FROM client_fund_statement_items i
                JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
                AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)) x ON TRUE
            WHERE r.firm_id=$1 AND r.contact_id=$2")
            .bind(firm_id).bind(contact_id).scalar::<i64>().await?.unwrap_or(0);
        if balance == 0 { return Err(field_error("contact_id", "Não há saldo pendente para cadastrar dados de transferência.")); }
        tx.query("INSERT INTO client_fund_bank_details(firm_id,contact_id,details_encrypted,updated_at) VALUES($1,$2,$3,now()) ON CONFLICT(firm_id,contact_id) DO UPDATE SET details_encrypted=EXCLUDED.details_encrypted,updated_at=now()")
            .bind(firm_id).bind(contact_id).bind(encrypted).insert().await?;
        audit(tx,firm_id,audit_user_id,"finance.client_fund.bank_details.updated","Contact",contact_id,json!({"kind":"bank_details"})).await?;
        Ok(())
    }).await
}

pub async fn delete_bank_details(firm_id: i64, contact_id: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        ensure_client(tx, firm_id, contact_id).await?;
        tx.query("DELETE FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2")
            .bind(firm_id)
            .bind(contact_id)
            .delete()
            .await?;
        audit(
            tx,
            firm_id,
            audit_user_id,
            "finance.client_fund.bank_details.deleted",
            "Contact",
            contact_id,
            json!({"kind":"bank_details"}),
        )
        .await?;
        Ok(())
    })
    .await
}

pub fn csv_cell(value: &str) -> String {
    let safe = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.client_fund_key_rotation='on'").statement().await?;
        let receipts=tx.query("SELECT id,firm_id,description_encrypted FROM client_fund_receipts ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        let mut count=0;
        for (id,firm_id,value) in receipts {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_receipts SET description_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let statements=tx.query("SELECT id,firm_id,tax_description_encrypted FROM client_fund_statements WHERE tax_description_encrypted IS NOT NULL ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in statements {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_statements SET tax_description_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let statements=tx.query("SELECT id,firm_id,proof_reference_encrypted FROM client_fund_statements ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in statements {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_statements SET proof_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let reversals=tx.query("SELECT id,firm_id,reason_encrypted FROM client_fund_statement_reversals ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in reversals {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_statement_reversals SET reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let reversals=tx.query("SELECT id,firm_id,reason_encrypted FROM client_fund_receipt_reversals ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in reversals {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_receipt_reversals SET reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let authorizations=tx.query("SELECT id,firm_id,clause_encrypted FROM fee_retention_authorizations WHERE clause_encrypted IS NOT NULL ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in authorizations {
            if value.uses_previous_key() {
                tx.query("UPDATE fee_retention_authorizations SET clause_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let references=tx.query("SELECT id,firm_id,document_reference_encrypted FROM fee_retention_authorizations ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (id,firm_id,value) in references {
            if value.uses_previous_key() {
                tx.query("UPDATE fee_retention_authorizations SET document_reference_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(id).update().await?;
                count+=1;
            }
        }
        let bank_details=tx.query("SELECT contact_id,firm_id,details_encrypted FROM client_fund_bank_details ORDER BY firm_id,contact_id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        for (contact_id,firm_id,value) in bank_details {
            if value.uses_previous_key() {
                tx.query("UPDATE client_fund_bank_details SET details_encrypted=$1 WHERE firm_id=$2 AND contact_id=$3")
                    .bind(crypt::encrypt_string(value.as_str())?).bind(firm_id).bind(contact_id).update().await?;
                count+=1;
            }
        }
        Ok(count)
    }).await
}

pub async fn sweep_critical_tasks() -> laravel::Result<u64> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date();
    let candidates=db::query!("SELECT r.firm_id,r.id,r.legal_case_id,r.cleared_on::text FROM client_fund_receipts r
        WHERE NOT EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id)
          AND r.gross_cents>COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
              WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0)
          AND NOT EXISTS(SELECT 1 FROM client_fund_critical_tasks t WHERE t.firm_id=r.firm_id AND t.receipt_id=r.id)
        ORDER BY r.firm_id,r.id")
        .select_as::<(i64,i64,Option<i64>,String)>().await?;
    let mut created = 0;
    for (firm_id, receipt_id, case_id, cleared_on) in candidates {
        let cleared = cleared_on.parse::<Date>().map_err(|_| laravel::abort(500))?;
        let deadline = pass_on_deadline(cleared);
        if today < deadline.critical_on {
            continue;
        }
        db::transaction(async |tx| {
            lock_firm(tx,firm_id).await?;
            let still_open=tx.query("SELECT id FROM client_fund_receipts r WHERE r.firm_id=$1 AND r.id=$2
                AND NOT EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id)
                AND r.gross_cents>COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                    WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0)
                AND NOT EXISTS(SELECT 1 FROM client_fund_critical_tasks t WHERE t.firm_id=r.firm_id AND t.receipt_id=r.id) FOR UPDATE")
                .bind(firm_id).bind(receipt_id).scalar::<i64>().await?;
            if still_open.is_none() { return Ok(false); }
            let responsible=if let Some(case_id)=case_id {
                tx.query("SELECT responsible_user_id FROM legal_cases WHERE firm_id=$1 AND id=$2")
                    .bind(firm_id).bind(case_id).scalar::<Option<i64>>().await?.flatten()
            } else { None };
            let assignee=if let Some(user_id)=responsible { Some(user_id) } else {
                tx.query("SELECT fu.user_id FROM firm_user fu JOIN profiles p ON p.id=fu.profile_id
                    WHERE fu.firm_id=$1 AND fu.active AND p.name='Administrator' ORDER BY fu.id LIMIT 1")
                    .bind(firm_id).scalar::<i64>().await?
            };
            let Some(assignee)=assignee else { return Ok(false); };
            let task_id=tx.query("INSERT INTO tasks(firm_id,legal_case_id,assignee_id,area,title,description,status,due_on,created_by_id)
                VALUES($1,$2,$3,$4,'Repasse pendente de valores de terceiros','O prazo de repasse de valores recebidos para o cliente ultrapassou cinco dias úteis.','todo',$5::date,NULL) RETURNING id")
                .bind(firm_id).bind(case_id).bind(assignee).bind(if case_id.is_some(){"law"}else{"adm"}).bind(deadline.critical_on.to_string())
                .insert_returning_id().await?.ok_or_else(||laravel::abort(500))?;
            tx.query("INSERT INTO client_fund_critical_tasks(firm_id,receipt_id,task_id) VALUES($1,$2,$3)")
                .bind(firm_id).bind(receipt_id).bind(task_id).insert().await?;
            audit(tx,firm_id,assignee,"finance.client_fund.critical_task.created","Task",task_id,json!({"kind":"pass_on_overdue","receipt_id":receipt_id})).await?;
            Ok(true)
        }).await.map(|was_created| { if was_created { created+=1; } })?;
    }
    Ok(created)
}

fn validate_receipt(input: &NewReceipt<'_>) -> laravel::Result<()> {
    if input.gross_cents <= 0
        || input.cleared_on.parse::<Date>().is_err()
        || !matches!(
            input.origin,
            "levantamento" | "acordo" | "deposito" | "reembolso_parte_contraria" | "outro"
        )
        || input.description.trim().is_empty()
        || input.description.chars().count() > 240
    {
        return Err(field_error(
            "receipt",
            "Confira a origem, o valor, a data e a descrição do recebimento.",
        ));
    }
    Ok(())
}

async fn lock_firm(tx: &mut AnyTransaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

async fn ensure_client(tx: &mut AnyTransaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let kind = tx
        .query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if kind != "client" {
        return Err(field_error("contact_id", "Selecione um cliente."));
    }
    Ok(())
}

async fn ensure_case_client(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    case_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    let linked = tx
        .query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(case_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if linked != Some(contact_id) {
        return Err(field_error(
            "legal_case_id",
            "O processo deve pertencer ao cliente selecionado.",
        ));
    }
    Ok(())
}

fn category(categories: &[(i64, String)], code: &str) -> Option<i64> {
    categories.iter().find(|row| row.1 == code).map(|row| row.0)
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    crate::services::crm_funnel::field_error(field, message)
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
    tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,$3,$4,$5,$6,now())")
        .bind(firm_id).bind(user_id).bind(action).bind(subject).bind(id).bind(metadata).insert().await?;
    Ok(())
}
