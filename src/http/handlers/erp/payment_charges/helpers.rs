use crate::models::{LegalCase, SealedCaseView, User};
use laravel::db::{self};

pub(super) async fn ensure_exists(firm_id: i64, table: &str, id: i64) -> laravel::Result<()> {
    let exists = match table {
        "finance_titles" => !db::query!("SELECT id FROM finance_titles WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        "contacts" => !db::query!("SELECT id FROM contacts WHERE firm_id={firm_id} AND id={id}")
            .select_as::<(i64,)>()
            .await?
            .is_empty(),
        _ => false,
    };
    if exists { Ok(()) } else { Err(laravel::abort(404)) }
}

pub(super) async fn ensure_title_case_visible(user: &User, firm_id: i64, title_id: i64) -> laravel::Result<()> {
    let case_id =
        db::query!("SELECT legal_case_id FROM finance_title_links WHERE firm_id={firm_id} AND title_id={title_id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten();
    if let Some(case_id) = case_id
        && !case_visible(user, firm_id, case_id, "finance_charge").await?
    {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub(super) async fn case_visible(
    user: &User,
    firm_id: i64,
    case_id: i64,
    surface: &'static str,
) -> laravel::Result<bool> {
    if !LegalCase::can_view_id(user.id, firm_id, Some(case_id)).await? {
        return Ok(false);
    }
    let legal_case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm_id) & LegalCase::id.eq(case_id))
        .first()
        .await?;
    if let Some(legal_case) = legal_case {
        SealedCaseView::record(user.id, &legal_case, surface).await?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub(super) async fn ensure_connection(firm_id: i64, id: i64) -> laravel::Result<()> {
    db::query!("SELECT id FROM payment_provider_connections WHERE firm_id={firm_id} AND id={id}")
        .select_as::<(i64,)>()
        .await?
        .first()
        .map(|_| ())
        .ok_or_else(|| laravel::abort(404))
}

pub(super) fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
