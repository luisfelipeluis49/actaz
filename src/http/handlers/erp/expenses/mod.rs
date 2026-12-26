use laravel::http::UploadedFile;
use laravel::prelude::*;
use serde_json::Value;

mod difference;
mod list;
mod receipts;
mod reimburse;
mod support;
mod write;

use list::{case_index, index};
use receipts::{download_receipt, upload_receipt};
use reimburse::{opponent_reimbursement, reimbursement};
use write::{cancel, store, update};

const PATH: &str = "/erp/financeiro/despesas";

pub fn routes(route: &mut Router) {
    route.get(PATH, index);
    route.get("/erp/juridico/cases/{id}/despesas", case_index);
    route.post(PATH, store);
    route.put("/erp/financeiro/despesas/{id}", update);
    route.post("/erp/financeiro/despesas/{id}/cancelamentos", cancel);
    route.post("/erp/financeiro/despesas/{id}/comprovantes", upload_receipt);
    route.get("/erp/financeiro/comprovantes/{id}", download_receipt);
    route.post("/erp/financeiro/despesas/reembolsos", reimbursement);
    route.post(
        "/erp/financeiro/despesas/{id}/reembolso-parte-contraria",
        opponent_reimbursement,
    );
    route.post("/erp/financeiro/despesas/{id}/diferenca", difference::bill);
    route.post(
        "/erp/financeiro/despesas/{id}/diferenca/desistencia",
        difference::give_up,
    );
}

#[laravel::query]
struct ExpenseFilterTargets {
    case_id: Option<Value>,
    contact_id: Option<Value>,
    status: Option<Value>,
    funding_state: Option<Value>,
    page: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct ExpenseTargets {
    legal_case_id: Option<Value>,
    category_id: Option<Value>,
    payment_account_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct ExpenseInput {
    legal_case_id: i64,
    incurred_on: String,
    amount_brl: String,
    category_id: i64,
    /// A blank field arrives as `None`. Only an edit of an unreadable description may leave it blank.
    description: Option<String>,
    supplier: Option<String>,
    reimbursable: bool,
    funding_state: String,
    paid_on: Option<String>,
    payment_account_id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
struct ReceiptInput {
    #[validate(required, max_kilobytes(10240))]
    receipt: UploadedFile,
}

#[laravel::input]
#[validate(authenticated)]
struct ReimbursementTargets {
    expense_ids: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct ReimbursementInput {
    expense_ids: Vec<i64>,
    due_on: String,
}

#[laravel::input]
#[validate(authenticated)]
struct OpponentTargets {
    account_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct OpponentInput {
    account_id: i64,
    amount_brl: String,
    received_on: String,
}
