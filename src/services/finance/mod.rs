//! Finance operations for rules 8, 20 (data model), 21 and 22.
use laravel::db::Transaction;
use laravel::validation::InvalidInput;
use serde_json::Value;

mod accounts;
mod book;
mod closed_months;
mod entries;
mod entry_reverse;
mod forecast;
mod receiving;
mod rotate;
mod title_cancel;
mod title_create;
mod title_settle;
mod title_settle_provider;
mod titles;
mod types;

pub use accounts::*;
pub use book::*;
pub use closed_months::*;
pub use entries::*;
pub use entry_reverse::*;
pub use forecast::*;
pub use receiving::*;
pub use rotate::*;
pub use title_cancel::*;
pub use title_create::*;
pub use title_settle::*;
pub use title_settle_provider::*;
pub use titles::*;
pub use types::*;

/// Today in São Paulo. The clock of the application, so that a test can set it.
pub fn today() -> laravel::Result<laravel::time::civil::Date> {
    Ok(laravel::now().in_tz("America/Sao_Paulo")?.date())
}

struct AuditEvent<'a> {
    firm_id: i64,
    user_id: i64,
    action: &'a str,
    subject_type: &'a str,
    subject_id: Option<i64>,
    subject_key: Option<&'a str>,
    metadata: Value,
}

/// Locks the firm row so concurrent postings for the same firm run one after another.
async fn lock_firm_update_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// A validation error on one input field.
fn invalid_field(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

async fn audit_tx(tx: &mut Transaction<'_>, event: AuditEvent<'_>) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO activity_log (firm_id, user_id, action, subject_type, subject_id, subject_key, metadata, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())",
    )
    .bind(event.firm_id)
    .bind(event.user_id)
    .bind(event.action)
    .bind(event.subject_type)
    .bind(event.subject_id)
    .bind(event.subject_key)
    .bind(event.metadata)
    .insert()
    .await?;
    Ok(())
}

fn personal_expense_error() -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(
        "category_id",
        "Despesas pessoais não podem ser lançadas nos livros da sociedade. Registre pró-labore, distribuição de lucros ou adiantamento de distribuição de lucros.",
    );
    errors.into()
}
