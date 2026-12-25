use laravel::db::FromRow;
use serde::Serialize;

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
    /// Invoices tell the client to pay into it.
    pub shown_on_invoices: bool,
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
    pub active_title_settlement_id: Option<i64>,
    /// The closed month that it corrects, as its first day.
    pub corrects_month: Option<String>,
    pub transfer_group_id: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct BookRow {
    pub category_code: String,
    pub category_name: String,
    pub direction: String,
    pub total_cents: String,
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
