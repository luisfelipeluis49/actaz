use laravel::auth::Authenticated;
use laravel::db::query;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::contact::find_contact;
use crate::models::profile::FirmUserPolicy;
use crate::models::{ContactPolicy, User};
use crate::services::crm_retention::ConflictRecord;
use crate::support::lenient_encrypted::{UNREADABLE_TEXT, shown};

const CONFLICT_RECORDS: &str = "crm_conflict_records";
use crate::services::{crm_funnel, crm_retention};

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let contact = find_contact(ctx.firm.id, contact_id).await?;
    user.authorize(ContactPolicy::erase, &contact).await?;
    if !Box::pin(crm_retention::request_erasure(ctx.firm.id, contact_id, user.id)).await? {
        return Err(crm_funnel::field_error(
            "erasure",
            "Os dados são mantidos até o fim do prazo de retenção, conforme os arts. 7º, VI, e 16, I, da LGPD.",
        ));
    }
    inertia::clear_history()?;
    Ok(Redirect::to("/erp/crm/contacts"))
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    records(&user, None).await
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    records(&user, Some(id)).await
}

/// The names in the record, or the words of the page when no key opens them: the record stays in the list.
fn opponents(row: &ConflictRecord) -> laravel::Result<Vec<String>> {
    match row.opposing_party_names.read(CONFLICT_RECORDS, row.id) {
        Ok(Some(names)) => serde_json::from_str(names).map_err(|_| laravel::abort(500)),
        Ok(None) => Ok(Vec::new()),
        Err(_) => Ok(vec![UNREADABLE_TEXT.to_owned()]),
    }
}

async fn records(user: &User, id: Option<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(FirmUserPolicy::view_crm_conflict_records, firm_id)
        .await?;
    let rows = query!(
        "SELECT id, kind, subject_name, opposing_party_names, triage_date, erased_on
         FROM crm_conflict_records WHERE firm_id = {firm_id} AND ({id}::bigint IS NULL OR id = {id})
         ORDER BY erased_on DESC, id DESC"
    )
    .select_as::<ConflictRecord>()
    .await?;
    if id.is_some() && rows.is_empty() {
        return Err(laravel::abort(404));
    }
    let records = rows
        .iter()
        .map(|row| {
            let opponents = opponents(row)?;
            Ok(json!({
                "id": row.id,
                "kind": row.kind.as_str(),
                "name": shown(&row.subject_name, CONFLICT_RECORDS, row.id),
                "opponents": opponents,
                "triage_date": row.triage_date,
                "erased_on": row.erased_on,
            }))
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    Ok(inertia::render(
        "Erp/Crm/ConflictRecords",
        props! { firm => ctx.firm, records => records },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}
