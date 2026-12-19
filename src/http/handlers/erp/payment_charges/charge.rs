use crate::config::site::Site;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmUser, User};
use crate::services::{finance, payments};
use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db;
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::ValidRequest;

use super::{PATH, ensure_exists, ensure_title_case_visible, field_error};

#[laravel::input]
#[validate(authenticated)]
pub(super) struct BoletoConfirmationInput {
    provider_confirmed: bool,
    #[validate(required)]
    provider_on: Date,
    #[validate(required, max_length(120))]
    provider_reference: String,
    settings_verified: bool,
    #[validate(required)]
    settings_on: Date,
    #[validate(required, max_length(120))]
    settings_reference: String,
    dashboard_verified: bool,
    #[validate(required)]
    dashboard_on: Date,
    #[validate(required, max_length(120))]
    dashboard_reference: String,
    serasa_verified: bool,
    #[validate(required)]
    serasa_on: Date,
    #[validate(required, max_length(120))]
    serasa_reference: String,
}

#[laravel::input]
#[validate(authenticated)]
struct ChargeInput {
    #[validate(required)]
    kind: String,
    amount_brl: Option<String>,
    #[validate(required)]
    due_on: Date,
}

#[laravel::input]
#[validate(authenticated)]
struct RawChargeInput {
    kind: Option<String>,
    amount_brl: Option<String>,
    due_on: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
struct RawPayerDocumentInput {
    document_kind: Option<String>,
    document: Option<String>,
}

pub(super) async fn record_boleto_confirmation(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<BoletoConfirmationInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::administer_accounts, ctx.firm.id).await?;
    let (input, _) = input.into_parts();
    payments::record_boleto_attestations(
        ctx.firm.id,
        payments::BoletoAttestations {
            provider_confirmed: input.provider_confirmed,
            provider_on: &input.provider_on.to_string(),
            provider_reference: &input.provider_reference,
            settings_verified: input.settings_verified,
            settings_on: &input.settings_on.to_string(),
            settings_reference: &input.settings_reference,
            dashboard_verified: input.dashboard_verified,
            dashboard_on: &input.dashboard_on.to_string(),
            dashboard_reference: &input.dashboard_reference,
            serasa_verified: input.serasa_verified,
            serasa_on: &input.serasa_on.to_string(),
            serasa_reference: &input.serasa_reference,
        },
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

pub(super) async fn store_payer_document(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "contacts", contact_id).await?;
    let input: RawPayerDocumentInput = request.parse()?;
    let document_kind = input
        .document_kind
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| field_error("document_kind", "Informe o tipo de documento."))?;
    let document = input
        .document
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| field_error("document", "Informe o CPF ou CNPJ."))?;
    let membership = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    payments::save_payer_document(
        ctx.firm.id,
        contact_id,
        &document_kind,
        &document,
        membership.id,
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH))
}

pub(super) async fn create_charge(
    Authenticated(user): Authenticated<User>,
    Params(title_id): Params<i64>,
    config: Section<Site>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    ensure_exists(ctx.firm.id, "finance_titles", title_id).await?;
    ensure_title_case_visible(&user, ctx.firm.id, title_id).await?;
    let input: RawChargeInput = request.parse()?;
    let (kind, amount_cents, due_on) = parse_charge_input(&input)?;
    if config.uses_fake_payment_provider() {
        payments::create_charge(
            ctx.firm.id,
            title_id,
            kind,
            amount_cents,
            &due_on,
            payments::configured_test_provider(),
            user.id,
        )
        .await?;
    } else {
        payments::create_charge(
            ctx.firm.id,
            title_id,
            kind,
            amount_cents,
            &due_on,
            &payments::AsaasProvider,
            user.id,
        )
        .await?;
    }
    Ok(Redirect::to(PATH))
}

/// Validates the charge kind (boleto or PIX), the optional amount in cents and the due date.
fn parse_charge_input(input: &RawChargeInput) -> laravel::Result<(&str, Option<i64>, String)> {
    let kind = input
        .kind
        .as_deref()
        .filter(|value| matches!(*value, "boleto" | "pix"))
        .ok_or_else(|| field_error("kind", "Selecione boleto ou PIX."))?;
    let amount_cents = match input.amount_brl.as_deref().filter(|value| !value.trim().is_empty()) {
        Some(value) => Some(
            finance::parse_brl_cents(value)
                .ok_or_else(|| field_error("amount_brl", "Informe um valor em reais válido."))?,
        ),
        None => None,
    };
    let due_on = input
        .due_on
        .as_deref()
        .and_then(|value| value.parse::<Date>().ok())
        .ok_or_else(|| field_error("due_on", "Informe uma data válida."))?
        .to_string();
    Ok((kind, amount_cents, due_on))
}

pub(super) async fn cancel_charge(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    config: Section<Site>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let title_id = db::query!("SELECT title_id FROM finance_charges WHERE firm_id={ctx.firm.id} AND id={id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    ensure_title_case_visible(&user, ctx.firm.id, title_id).await?;
    if config.uses_fake_payment_provider() {
        payments::cancel_charge(ctx.firm.id, id, payments::configured_test_provider(), user.id).await?;
    } else {
        payments::cancel_charge(ctx.firm.id, id, &payments::AsaasProvider, user.id).await?;
    }
    Ok(Redirect::to(PATH))
}
