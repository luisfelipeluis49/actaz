//! Separation of duties on a title: who created it neither settles nor cancels it, unless the firm relaxed the rule.

use laravel::db;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::User;
use crate::services::sod::{self, SodRule};

/// What the rule stops for this user, so that the page can say it before a form is filled in (#519).
#[derive(Debug, Default, Serialize)]
pub(super) struct OwnTitles {
    /// Titles that this user created and somebody else has to settle or cancel. Empty while the rule is relaxed.
    title_ids: Vec<i64>,
    /// Nobody else in the firm may do it either.
    nobody_else: bool,
}

pub(super) async fn own_titles(firm_id: i64, user_id: i64, kind: &str) -> laravel::Result<OwnTitles> {
    if sod::is_relaxed(firm_id, SodRule::FinanceTitleSettle).await? {
        return Ok(OwnTitles::default());
    }
    let title_ids = db::query!(
        "SELECT t.id FROM finance_titles t JOIN firm_user fu ON fu.firm_id = t.firm_id AND fu.id = t.created_by
         WHERE t.firm_id = {firm_id} AND t.kind = {kind} AND t.status IN ('aberto','parcial')
           AND fu.user_id = {user_id}
         ORDER BY t.id"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(id,)| id)
    .collect();
    let others = db::query!(
        "SELECT count(DISTINCT fu.user_id) FROM firm_user fu
         JOIN profile_permission pp ON pp.profile_id = fu.profile_id
         JOIN permissions p ON p.id = pp.permission_id
         WHERE fu.firm_id = {firm_id} AND fu.user_id <> {user_id} AND fu.active AND fu.status = 'ativo'
           AND fu.removed_at IS NULL AND p.key = 'finance.manage'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default();
    Ok(OwnTitles {
        title_ids,
        nobody_else: others == 0,
    })
}

/// Separation of duties: the user settling or cancelling a title must not be its creator.
pub(super) async fn enforce_title_sod(user: &User, ctx: &FirmContext, id: i64) -> laravel::Result<()> {
    let creator_user_id = db::query!(
        "SELECT fu.user_id FROM finance_titles t
         JOIN firm_user fu ON fu.firm_id = t.firm_id AND fu.id = t.created_by
         WHERE t.firm_id = {ctx.firm.id} AND t.id = {id}"
    )
    .scalar::<i64>()
    .await?;
    sod::enforce(
        ctx.firm.id,
        user.id,
        creator_user_id,
        SodRule::FinanceTitleSettle,
        "FinanceTitle",
        id,
    )
    .await
}
