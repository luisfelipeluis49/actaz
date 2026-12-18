use super::*;

#[laravel::input]
#[validate(authenticated)]
pub(super) struct ReceiptTargets {
    pub(super) contact_id: Option<Value>,
    pub(super) legal_case_id: Option<Value>,
    pub(super) account_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct ReceiptInput {
    pub(super) contact_id: i64,
    pub(super) legal_case_id: Option<i64>,
    pub(super) account_id: i64,
    pub(super) origin: String,
    pub(super) gross_cents: String,
    pub(super) cleared_on: String,
    pub(super) description: String,
}

pub(super) async fn store_receipt(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let targets: ReceiptTargets = request.parse()?;
    let contact_id = target_id(targets.contact_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "contacts", contact_id).await?;
    let case_id = target_id(targets.legal_case_id.as_ref());
    check_receipt_case(&user, &ctx, case_id, contact_id).await?;
    let account_id = target_id(targets.account_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "finance_accounts", account_id).await?;
    let input: ReceiptInput = request.validate().await?;
    if input.contact_id != contact_id || input.legal_case_id != case_id || input.account_id != account_id {
        return Err(laravel::abort(404));
    }
    let cents = parse_gross_cents(&input.gross_cents)?;
    client_funds::create_receipt(
        ctx.firm.id,
        client_funds::NewReceipt {
            contact_id,
            legal_case_id: case_id,
            origin: &input.origin,
            gross_cents: cents,
            cleared_on: &input.cleared_on,
            description: &input.description,
            account_id,
            created_by: ctx.membership.id,
            audit_user_id: user.id,
        },
    )
    .await?;
    Ok(Redirect::to(PATH))
}

/// A receipt may only point at a case of the same contact; sealed cases are recorded as viewed.
async fn check_receipt_case(
    user: &User,
    ctx: &FirmContext,
    case_id: Option<i64>,
    contact_id: i64,
) -> laravel::Result<()> {
    let Some(case_id) = case_id else {
        return Ok(());
    };
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    if legal_case.contact_id != Some(contact_id) {
        return Err(laravel::abort(404));
    }
    if legal_case.is_sealed {
        SealedCaseView::record(user.id, &legal_case, "client_fund_receipt").await?;
    }
    Ok(())
}

fn parse_gross_cents(value: &str) -> laravel::Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|c| *c > 0)
        .ok_or_else(|| field_error("gross_cents", "Informe o valor em centavos."))
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct AuthorizationTargets {
    pub(super) contact_id: Option<Value>,
    pub(super) legal_case_id: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct AuthorizationInput {
    pub(super) contact_id: i64,
    pub(super) legal_case_id: Option<i64>,
    pub(super) kind: String,
    pub(super) document_reference: String,
    pub(super) clause: Option<String>,
    pub(super) signed_on: Option<String>,
}

pub(super) async fn store_authorization(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let targets: AuthorizationTargets = request.parse()?;
    let contact_id = target_id(targets.contact_id.as_ref()).ok_or_else(|| laravel::abort(404))?;
    ensure_exists(ctx.firm.id, "contacts", contact_id).await?;
    let case_id = target_id(targets.legal_case_id.as_ref());
    if let Some(case_id) = case_id {
        let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
        if case.contact_id != Some(contact_id) {
            return Err(laravel::abort(404));
        }
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_authorization").await?;
        }
    }
    let input: AuthorizationInput = request.validate().await?;
    if input.contact_id != contact_id || input.legal_case_id != case_id {
        return Err(laravel::abort(404));
    }
    client_funds::create_fee_authorization(
        ctx.firm.id,
        contact_id,
        case_id,
        &input.kind,
        &input.document_reference,
        input.clause.as_deref(),
        input.signed_on.as_deref(),
        ctx.membership.id,
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

pub(super) async fn revoke_authorization(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "fee_retention_authorizations", id).await?;
    let firm_id = ctx.firm.id;
    let case_id =
        db::query!("SELECT legal_case_id FROM fee_retention_authorizations WHERE firm_id={firm_id} AND id={id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten();
    if let Some(case_id) = case_id {
        let case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
        if case.is_sealed {
            SealedCaseView::record(user.id, &case, "client_fund_authorization").await?;
        }
    }
    client_funds::revoke_fee_authorization(ctx.firm.id, id, user.id).await?;
    Ok(Redirect::to(PATH))
}
