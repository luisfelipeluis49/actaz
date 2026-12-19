//! Merging a contact into another one: the target search and the merge itself.

use super::*;

#[derive(Serialize, db::FromRow)]
struct MergeTarget {
    id: i64,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    contact_type: String,
}

pub(super) async fn merge_targets(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Query(filters): Query<ContactFilters>,
) -> laravel::Result<impl IntoResponse> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let source = find_contact(firm_id, id).await?;
    user.authorize(ContactPolicy::erase, &source).await?;
    let targets = match filters.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        Some(q) => {
            db::table("contacts")
                .select(["id", "name", "email", "phone", "contact_type"])
                .filter(
                    Contact::firm_id.eq(firm_id)
                        & Contact::id.ne(id)
                        & Contact::anonymized_at.is_null()
                        & search_condition(q),
                )
                .order_by(Contact::name.asc())
                .order_by(Contact::id.asc())
                .limit(20)
                .get::<MergeTarget>()
                .await?
        }
        None => Vec::new(),
    };
    Ok(Json(targets).with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct MergeInput {
    target_contact_id: i64,
}

pub(super) async fn merge(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let source = find_contact(firm_id, id).await?;
    user.authorize(ContactPolicy::erase, &source).await?;
    let input: MergeInput = request.parse()?;
    find_contact(firm_id, input.target_contact_id).await?;
    let input: MergeInput = request.validate().await?;
    crate::services::contact_merge::merge(&user, firm_id, id, input.target_contact_id).await?;
    inertia::clear_history()?;
    Ok(Redirect::to(format!("/erp/crm/contacts/{}", input.target_contact_id)))
}
