use super::*;

pub(super) const AUTHORIZATIONS: &str = "fee_retention_authorizations";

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
        proof_reference: LenientEncrypted<String>,
        tax_description: LenientEncrypted<String>,
        reversed: bool,
    }
    db::query!("SELECT s.id,s.year,s.number,s.contact_id,c.name AS client_name,s.gross_cents::text AS gross_cents,s.fees_cents::text AS fees_cents,s.expenses_cents::text AS expenses_cents,s.tax_cents::text AS tax_cents,s.net_cents::text AS net_cents,s.transferred_on::text AS transferred_on,s.proof_reference_encrypted AS proof_reference,s.tax_description_encrypted AS tax_description,
        EXISTS(SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id=s.firm_id AND r.statement_id=s.id) AS reversed
        FROM client_fund_statements s JOIN contacts c ON c.firm_id=s.firm_id AND c.id=s.contact_id WHERE s.firm_id={firm_id} ORDER BY s.year DESC,s.number DESC")
        .select_as::<StoredStatement>().await?.into_iter().map(|row|Ok(ClientFundStatementRow {
            id:row.id,year:row.year,number:row.number,contact_id:row.contact_id,client_name:row.client_name,
            gross_cents:row.gross_cents,fees_cents:row.fees_cents,expenses_cents:row.expenses_cents,
            tax_cents:row.tax_cents,net_cents:row.net_cents,transferred_on:row.transferred_on,
            proof_reference:shown(&row.proof_reference,"client_fund_statements",row.id),tax_description:row.tax_description.shown("client_fund_statements",row.id),reversed:row.reversed,
        })).collect::<laravel::Result<Vec<_>>>()
}

pub async fn statement(firm_id: i64, statement_id: i64) -> laravel::Result<Option<ClientFundStatementRow>> {
    Ok(statements(firm_id)
        .await?
        .into_iter()
        .find(|row| row.id == statement_id))
}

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
    authorization_id: Option<i64>,
    authorization_reference: LenientEncrypted<String>,
    authorization_clause: LenientEncrypted<String>,
    authorization_signed_on: Option<String>,
}

pub async fn statement_items(firm_id: i64, statement_id: i64) -> laravel::Result<Vec<StatementItemRow>> {
    let rows = db::query!(
        "SELECT i.receipt_id,i.origin,i.cleared_on::text AS cleared_on,i.legal_case_id,
        CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
        i.gross_cents::text AS gross_cents,i.fee_cents::text AS fee_cents,i.expense_cents::text AS expense_cents,
        i.tax_cents::text AS tax_cents,i.net_cents::text AS net_cents,i.case_fee_agreement_id,
        i.authorization_id,a.kind AS authorization_kind,a.document_reference_encrypted AS authorization_reference,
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
        let basis = fee_basis(firm_id, &row).await?;
        items.push(item_row(row, basis));
    }
    Ok(items)
}

type FeeBasis = (Option<String>, Option<String>, Option<String>, Option<String>);

/// (kind, reference, clause, signed on) of the retention authorization, or of the fee agreement that replaced it.
async fn fee_basis(firm_id: i64, row: &StoredItem) -> laravel::Result<FeeBasis> {
    if let Some(agreement_id) = row.case_fee_agreement_id {
        let agreement = case_fees::agreement(firm_id, agreement_id).await?;
        let clause = case_fees::retention_clause(firm_id, agreement_id).await?;
        return Ok((
            Some("case_fee_agreement".to_owned()),
            agreement.contract_reference,
            clause,
            agreement.contract_reference_date,
        ));
    }
    let id = row.authorization_id.unwrap_or_default();
    Ok((
        row.authorization_kind.clone(),
        row.authorization_reference.shown(AUTHORIZATIONS, id),
        row.authorization_clause.shown(AUTHORIZATIONS, id),
        row.authorization_signed_on.clone(),
    ))
}

fn item_row(row: StoredItem, basis: FeeBasis) -> StatementItemRow {
    let (authorization_kind, authorization_reference, authorization_clause, authorization_signed_on) = basis;
    StatementItemRow {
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
    }
}

#[derive(FromRow)]
struct StoredExpense {
    expense_id: i64,
    amount_cents: String,
    legal_case_id: i64,
    case_reference: Option<String>,
    category_name: String,
    description: LenientEncrypted<String>,
    incurred_on: String,
    proof_reference: LenientEncrypted<String>,
}

pub async fn statement_expenses(firm_id: i64, statement_id: i64) -> laravel::Result<Vec<StatementExpenseRow>> {
    db::query!(
        "SELECT se.expense_id,se.amount_cents::text AS amount_cents,e.legal_case_id,
            CASE WHEN lc.is_sealed THEN 'Processo restrito' ELSE COALESCE(lc.case_number,lc.title) END AS case_reference,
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
            description: shown(&row.description, "case_expenses", row.expense_id),
            incurred_on: row.incurred_on,
            proof_reference: row.proof_reference.shown("case_expenses", row.expense_id),
        })
    })
    .collect()
}
