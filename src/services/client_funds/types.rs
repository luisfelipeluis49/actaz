use super::*;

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
    /// Asked when a fee is kept without a title from a client with a monthly or fixed fee.
    pub fee_for: Option<FeeFor<'a>>,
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
pub(super) struct ReceiptSnapshot {
    pub(super) id: i64,
    pub(super) contact_id: i64,
    pub(super) legal_case_id: Option<i64>,
    pub(super) account_id: i64,
    pub(super) origin: String,
    pub(super) cleared_on: String,
    pub(super) remaining_cents: i64,
}

#[derive(FromRow)]
pub(super) struct ExpenseSnapshot {
    pub(super) id: i64,
    pub(super) legal_case_id: i64,
    pub(super) title_id: Option<i64>,
    pub(super) amount_cents: i64,
    pub(super) competence_month: String,
    pub(super) status: String,
    pub(super) funding_state: String,
}

#[derive(FromRow)]
pub(super) struct FeeTitleSnapshot {
    pub(super) id: i64,
    pub(super) outstanding_cents: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct FeeRetentionTitleChoice {
    pub id: i64,
    pub contact_id: i64,
    pub legal_case_id: Option<i64>,
    pub outstanding_cents: String,
}
