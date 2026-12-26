use super::*;

pub async fn index(Authenticated(user): Authenticated<User>, Params(case_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    let agreements = case_fees::agreements(ctx.firm.id, case_id).await?;
    let events = case_fees::events(ctx.firm.id, case_id).await?;
    let reciprocal = case_fees::reciprocal_obligations(ctx.firm.id, case_id).await?;
    let destaque_requests = case_fees::destaque_requests(ctx.firm.id, case_id).await?;
    let accounts = finance::accounts(ctx.firm.id).await?;
    let firm_id = ctx.firm.id;
    let members = active_members(firm_id).await?;
    let mut event_views = Vec::new();
    for event in events {
        let history = case_fees::transitions(ctx.firm.id, event.id).await?;
        event_views.push(serde_json::json!({"event":event,"history":history}));
    }
    let can_manage = FinancePolicy::manage(&user, ctx.firm.id).await;
    let can_cancel = FinancePolicy::administer_accounts(&user, ctx.firm.id).await;
    let notice = nfse::fee_tax_notice(firm_id).await?;
    let billing_plan = plan::plan_view(firm_id, case_id).await?;
    let standing_fees = standing_views(firm_id, case_id, None).await?;
    Ok(inertia::render(
        "Erp/Law/Cases/Fees",
        props! { firm => ctx.firm,
            legal_case => serde_json::json!({"id":legal_case.id,"title":legal_case.title,"case_number":legal_case.case_number,"is_sealed":legal_case.is_sealed,"status":legal_case.status,"contact_id":legal_case.contact_id}),
            agreements => agreements, events => event_views, reciprocal => reciprocal, destaque_requests => destaque_requests,
            members => members, accounts => accounts, can_manage => can_manage, can_cancel => can_cancel,
            fee_tax_notice => notice, billing_plan => billing_plan,
            standing_fees => standing_fees },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_headers([("cache-control", "private, no-store"), ("pragma", "no-cache")]))
}

/// The fees that a new version can replace, or that an old one (`before`) could, as the form lists them.
pub(super) async fn standing_views(firm_id: i64, case_id: i64, before: Option<i32>) -> laravel::Result<Vec<Value>> {
    let fees = case_fees::standing_fees(firm_id, case_id, before).await?;
    let agreements = case_fees::agreements(firm_id, case_id).await?;
    let clients = fees.iter().filter_map(|fee| fee.client_id).collect();
    let names = fee_billing::contact_names(firm_id, clients).await?;
    let case_client = db::query!("SELECT contact_id FROM legal_cases WHERE firm_id={firm_id} AND id={case_id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    let view = |fee: &fee_billing::StandingFee| {
        let newest = agreements.iter().find(|own| own.version == fee.newest());
        let other = fee.client_id.filter(|id| Some(*id) != case_client);
        serde_json::json!({"id":fee.newest(),"versions":fee.versions,"fee_kind":fee.fee_kind,
            "amount_cents":(fee.amount_cents > 0).then(|| fee.amount_cents.to_string()),
            "success_bps":newest.and_then(|own| own.success_bps),
            "client":other.and_then(|id| names.get(&id))})
    };
    Ok(fees.iter().map(view).collect())
}

/// Active members with how each one is tied to the firm.
async fn active_members(firm_id: i64) -> laravel::Result<Vec<Value>> {
    let rows = db::query!(
        "SELECT fu.id,u.name,fu.vinculo FROM firm_user fu JOIN users u ON u.id=fu.user_id
        WHERE fu.firm_id={firm_id} AND fu.active ORDER BY u.name,fu.id"
    )
    .select_as::<(i64, String, String)>()
    .await?;
    let view = |(id, name, vinculo)| serde_json::json!({"id":id,"name":name,"vinculo":vinculo});
    Ok(rows.into_iter().map(view).collect())
}

pub async fn agreement_history(
    Authenticated(user): Authenticated<User>,
    Params((case_id, agreement_id)): Params<(i64, i64)>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    let agreement = case_fees::agreement(ctx.firm.id, agreement_id).await?;
    if agreement.legal_case_id != case_id {
        return Err(laravel::abort(404));
    }
    let history = case_fees::agreements(ctx.firm.id, case_id).await?;
    Ok(Json(history)
        .with_headers([("cache-control", "private, no-store"), ("pragma", "no-cache")])
        .into_response())
}

pub async fn sucumbencia_index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    user.authorize(LegalCasePolicy::view_any, ctx.firm.id).await?;
    let rows = case_fees::sucumbencia_summary(ctx.firm.id, user.id).await?;
    let events = case_fees::firm_events(ctx.firm.id, user.id).await?;
    Ok(inertia::render(
        "Erp/Finance/Sucumbencia",
        props! {firm=>ctx.firm,rows=>rows,events=>events},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_headers([("cache-control", "private, no-store")]))
}

pub async fn split_agreements_index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    user.authorize(FirmUserPolicy::manage_distribution, ctx.firm.id).await?;
    let agreements = case_fees::split_agreements(ctx.firm.id).await?;
    let firm_id = ctx.firm.id;
    let members = active_members(firm_id).await?;
    Ok(inertia::render(
        "Erp/Finance/SucumbenciaSplits",
        props! {firm=>ctx.firm,agreements=>agreements,members=>members},
    )
    .without_ssr()
    .encrypt_history(true)
    .with_headers([("cache-control", "private, no-store")]))
}
