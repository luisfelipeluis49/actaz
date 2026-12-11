//! Finance operations for rules 8, 20 (data model), 21 and 22.
use laravel::db::Transaction;
use laravel::validation::InvalidInput;
use serde_json::Value;

mod accounts;
mod book;
mod entries;
mod rotate;
mod title_cancel;
mod title_create;
mod title_settle;
mod titles;
mod types;

pub use accounts::*;
pub use book::*;
pub use entries::*;
pub use rotate::*;
pub use title_cancel::*;
pub use title_create::*;
pub use title_settle::*;
pub use titles::*;
pub use types::*;

struct AuditEvent<'a> {
    firm_id: i64,
    user_id: i64,
    action: &'a str,
    subject_type: &'a str,
    subject_id: Option<i64>,
    subject_key: Option<&'a str>,
    metadata: Value,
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
