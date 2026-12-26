//! How clients pay into an account of the firm, as its invoices say (#519).
use std::collections::BTreeMap;

use laravel::auth::Authenticated;

use super::*;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, User};
use crate::services::finance;

#[laravel::input]
#[validate(authenticated)]
#[serde(deny_unknown_fields)]
pub(super) struct ReceivingForm {
    #[validate(max_length(12))]
    bank_code: Option<String>,
    #[validate(max_length(30))]
    branch: Option<String>,
    /// Blank keeps the stored one.
    #[validate(max_length(80))]
    account_number: Option<String>,
    #[validate(max_length(80))]
    pix_key: Option<String>,
    shown_on_invoices: bool,
}

/// The stored keys, only for who may change them; `None` for one that cannot be read.
pub(super) async fn pix_keys_for(user: &User, firm_id: i64) -> laravel::Result<BTreeMap<i64, Option<String>>> {
    if !FinancePolicy::administer_accounts(user, firm_id).await {
        return Ok(BTreeMap::new());
    }
    finance::pix_keys(firm_id).await
}

/// Only an administrator decides where the clients send their money.
pub(super) async fn set_receiving(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_accounts", id).await?;
    let form: ReceivingForm = request.validate().await?;
    let filled = |text: &'_ Option<String>| {
        text.as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let number = accounts::read_account_number(form.account_number.as_deref())?;
    let (bank_code, branch, pix_key) = (filled(&form.bank_code), filled(&form.branch), filled(&form.pix_key));
    let input = finance::ReceivingInput {
        bank_code: bank_code.as_deref(),
        branch: branch.as_deref(),
        account_number: number.as_deref(),
        pix_key: pix_key.as_deref(),
        shown_on_invoices: form.shown_on_invoices,
    };
    finance::set_receiving(ctx.firm.id, id, input, user.id).await?;
    Ok(Redirect::to(PATH))
}
