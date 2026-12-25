use laravel::crypt::Encrypted;
use laravel::db;
use serde::Serialize;

#[derive(Debug, Serialize, db::FromRow)]
pub struct QueueRow {
    pub time_entry_id: i64,
    pub client_id: i64,
    pub client_name: String,
    pub legal_case_id: i64,
    pub case_label: String,
    pub is_sealed: bool,
    pub worked_on: laravel::time::civil::Date,
    pub minutes: i32,
    pub band_code: String,
    pub amount_cents: String,
}

#[derive(Debug, Serialize)]
pub struct ExpenseQueueRow {
    pub expense_id: i64,
    pub client_id: i64,
    pub client_name: String,
    pub legal_case_id: i64,
    pub case_label: String,
    pub incurred_on: String,
    pub amount_cents: String,
}

#[derive(Debug, Serialize, db::FromRow)]
pub struct InvoiceRow {
    pub id: i64,
    pub client_contact_id: i64,
    pub client_name: String,
    pub client_is_company: bool,
    pub client_is_simples_nacional: Option<bool>,
    pub status: String,
    pub invoice_number: Option<String>,
    pub issued_on: Option<String>,
    pub due_on: Option<String>,
    pub competence_month: String,
    pub gross_cents: String,
    pub expense_cents: String,
    /// `None` when a typed amount replaces it.
    pub irrf_cents: Option<String>,
    /// `None` when it was not calculated.
    pub csll_cents: Option<String>,
    /// PIS, COFINS and CSLL together, only on invoices from before the new rules.
    pub csrf_cents: String,
    pub iss_cents: String,
    /// Federal taxes withheld by the client, typed by a person; never a calculated tax.
    pub typed_withheld_cents: Option<String>,
    pub net_cents: String,
    pub nsfe_number: Option<String>,
    pub nsfe_issued_on: Option<String>,
    pub has_nsfe_xml: bool,
    pub has_free_text: bool,
}

/// An item of a draft. The handler hides the case of who may not see it.
#[derive(Debug, Serialize)]
pub struct InvoiceItemRow {
    pub id: i64,
    pub invoice_id: i64,
    pub kind: String,
    pub description: String,
    /// A person wrote the text of the activity for the client.
    pub has_own_text: bool,
    pub quantity_minutes: Option<i32>,
    pub amount_cents: String,
    /// Of a time item.
    pub worked_on: Option<String>,
    /// What the member wrote for the firm. It never goes to the client.
    pub work_note: Option<String>,
    #[serde(skip)]
    pub legal_case_id: Option<i64>,
}

#[derive(db::FromRow)]
pub(super) struct StoredInvoiceItem {
    pub(super) id: i64,
    pub(super) invoice_id: i64,
    pub(super) kind: String,
    pub(super) description: Encrypted<String>,
    pub(super) quantity_minutes: Option<i32>,
    pub(super) amount_cents: i64,
    pub(super) worked_on: Option<String>,
    pub(super) work_note: Option<Encrypted<String>>,
    pub(super) legal_case_id: Option<i64>,
}

#[derive(db::FromRow)]
pub(super) struct StoredInvoiceText {
    pub(super) id: i64,
    pub(super) firm_id: i64,
    pub(super) free_text_encrypted: Option<Encrypted<String>>,
}
