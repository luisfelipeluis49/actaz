//! Separation of duties on a title: who created it neither settles nor cancels it, unless the firm relaxed the rule.

use std::collections::HashSet;

use laravel::db;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{LegalCase, User};
use crate::services::sod::{self, SodRule};

/// What the rule stops for this user, so that the page can say it before a form is filled in (#519).
#[derive(Debug, Default, Serialize)]
pub(super) struct OwnTitles {
    /// Titles that this user created and somebody else has to settle or cancel. Empty while the rule is relaxed.
    title_ids: Vec<i64>,
    /// Those of them that nobody else in the firm may settle or cancel either.
    alone_ids: Vec<i64>,
}

pub(super) async fn own_titles(firm_id: i64, user_id: i64, kind: &str) -> laravel::Result<OwnTitles> {
    if sod::is_relaxed(firm_id, SodRule::FinanceTitleSettle).await? {
        return Ok(OwnTitles::default());
    }
    let own = db::query!(
        "SELECT t.id, l.legal_case_id FROM finance_titles t
         JOIN firm_user fu ON fu.firm_id = t.firm_id AND fu.id = t.created_by
         LEFT JOIN finance_title_links l ON l.firm_id = t.firm_id AND l.title_id = t.id
         WHERE t.firm_id = {firm_id} AND t.kind = {kind} AND t.status IN ('aberto','parcial')
           AND fu.user_id = {user_id}
         ORDER BY t.id"
    )
    .select_as::<(i64, Option<i64>)>()
    .await?;
    let title_ids = own.iter().map(|&(id, _)| id).collect();
    let alone_ids = without_colleague(firm_id, user_id, own).await?;
    Ok(OwnTitles { title_ids, alone_ids })
}

/// The titles, given with their case, that no other member may settle: that takes the right to handle money and, for
/// the title of a case, access to it.
async fn without_colleague(firm_id: i64, user_id: i64, titles: Vec<(i64, Option<i64>)>) -> laravel::Result<Vec<i64>> {
    if titles.is_empty() {
        return Ok(Vec::new());
    }
    let others = db::query!(
        "SELECT DISTINCT fu.user_id FROM firm_user fu
         JOIN profile_permission pp ON pp.profile_id = fu.profile_id
         JOIN permissions p ON p.id = pp.permission_id
         WHERE fu.firm_id = {firm_id} AND fu.user_id <> {user_id} AND fu.active AND fu.status = 'ativo'
           AND fu.removed_at IS NULL AND p.key = 'finance.manage'"
    )
    .select_as::<(i64,)>()
    .await?;
    let mut hidden: HashSet<i64> = titles.iter().filter_map(|&(_, case_id)| case_id).collect();
    for &(other,) in &others {
        if hidden.is_empty() {
            break;
        }
        for case_id in visible_cases(firm_id, other, &hidden).await? {
            hidden.remove(&case_id);
        }
    }
    Ok(titles
        .into_iter()
        .filter(|(_, case_id)| others.is_empty() || case_id.is_some_and(|id| hidden.contains(&id)))
        .map(|(id, _)| id)
        .collect())
}

pub(super) async fn visible_cases(firm_id: i64, user_id: i64, among: &HashSet<i64>) -> laravel::Result<Vec<i64>> {
    let among: Vec<i64> = among.iter().copied().collect();
    LegalCase::query()
        .filter(LegalCase::id.is_in(among) & LegalCase::visible_to(user_id, firm_id))
        .pluck(LegalCase::id)
        .await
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
