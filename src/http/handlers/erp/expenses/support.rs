use laravel::db;
use laravel::prelude::*;

use crate::models::{LegalCase, LegalCasePolicy, User};

pub(super) async fn visible_case(user: &User, firm_id: i64, case_id: i64) -> laravel::Result<LegalCase> {
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    Ok(legal_case)
}

pub(super) async fn ensure_exists(firm_id: i64, table: &str, id: i64) -> laravel::Result<()> {
    let exists = match table {
        "contacts" => {
            db::query!("SELECT EXISTS(SELECT 1 FROM contacts WHERE firm_id={firm_id} AND id={id})")
                .scalar::<bool>()
                .await?
        }
        "legal_cases" => {
            db::query!("SELECT EXISTS(SELECT 1 FROM legal_cases WHERE firm_id={firm_id} AND id={id})")
                .scalar::<bool>()
                .await?
        }
        "finance_categories" => {
            db::query!("SELECT EXISTS(SELECT 1 FROM finance_categories WHERE firm_id={firm_id} AND id={id})")
                .scalar::<bool>()
                .await?
        }
        "finance_accounts" => {
            db::query!("SELECT EXISTS(SELECT 1 FROM finance_accounts WHERE firm_id={firm_id} AND id={id})")
                .scalar::<bool>()
                .await?
        }
        _ => Some(false),
    }
    .unwrap_or(false);
    if exists { Ok(()) } else { Err(laravel::abort(404)) }
}

pub(super) fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
