use crate::http::handlers::adm::tax_settings;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, User};
use crate::services::{invoicing, portal};
use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::{Download, UploadedFile};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::portal::{is_checked, tell_client};
use super::{field_error, index, parse_optional_rate, value_i64};

#[laravel::input]
#[validate(authenticated)]
struct NsfeInput {
    nsfe_number: Option<String>,
    nsfe_issued_on: Option<String>,
    #[validate(extensions("xml").message("Anexe um XML de NFS-e válido."), max_kilobytes(1024).message("O XML deve ter no máximo 1 MB."))]
    nsfe_xml: Option<UploadedFile>,
}
#[laravel::input]
#[validate(authenticated)]
struct CancelInput {
    reason: String,
}
#[laravel::input]
#[validate(authenticated)]
struct IssSettingsInput {
    iss_rate_percent: Option<String>,
    iss_withheld: bool,
    iss_fixo: bool,
}

pub(super) async fn emit(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: Value = request.parse()?;
    let category_id = input.get("category_id").and_then(value_i64);
    let due_on = input.get("due_on").and_then(Value::as_str);
    let issued_on = input.get("issued_on").and_then(Value::as_str);
    if !input.get("show_in_portal").is_some_and(is_checked) {
        invoicing::emit_with_input(ctx.firm.id, id, category_id, due_on, issued_on, user.id).await?;
        return Ok(Redirect::back());
    }
    // Issued and shown together: an invoice that cannot be shown is not issued by this form either.
    let client_id = db::transaction(async |tx| {
        // The firm before the cases, as a save of a case does.
        invoicing::lock_firm(tx, ctx.firm.id).await?;
        portal::lock_cases_of_invoice(tx, ctx.firm.id, id).await?;
        invoicing::emit_in_transaction(tx, ctx.firm.id, id, category_id, due_on, issued_on, user.id).await?;
        portal::show_invoice_in(tx, (ctx.firm.id, id), user.id, portal::SECRET_CASE_AT_ISSUE).await
    })
    .await?;
    let status = tell_client(&request, &ctx.firm, client_id, "Fatura emitida e liberada no portal").await;
    Ok(Redirect::back().with("status", status))
}

pub(super) async fn cancel(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    if !db::query!("SELECT id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id}")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Err(laravel::abort(404));
    }
    let input: CancelInput = request.parse()?;
    invoicing::cancel(ctx.firm.id, id, &input.reason, user.id).await?;
    Ok(Redirect::back())
}

pub(super) async fn update_nsfe(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    if !db::query!("SELECT id FROM invoices WHERE firm_id={ctx.firm.id} AND id={id}")
        .scalar::<i64>()
        .await?
        .is_some()
    {
        return Err(laravel::abort(404));
    }
    let input: NsfeInput = request.validate().await?;
    let xml = read_nsfe_xml(&input).await?;
    let changed = invoicing::update_nsfe(
        ctx.firm.id,
        id,
        input.nsfe_number.as_deref(),
        input.nsfe_issued_on.as_deref(),
        xml.as_deref(),
        user.id,
    )
    .await?;
    if !changed {
        if request.header("x-inertia").is_some() {
            return Ok(index(Authenticated(user), request).await?.into_response());
        }
        return Ok((StatusCode::OK, Json(json!({"unchanged":true}))).with_header("cache-control", "private, no-store"));
    }
    Ok(Redirect::back().into_response())
}

/// Reads the uploaded NFS-e XML (at most 1 MB, UTF-8) when one was sent.
async fn read_nsfe_xml(input: &NsfeInput) -> laravel::Result<Option<String>> {
    let Some(file) = input.nsfe_xml.as_ref() else {
        return Ok(None);
    };
    if file.size() > 1_048_576 {
        return Err(field_error("nsfe_xml", "O XML deve ter no máximo 1 MB."));
    }
    let bytes = file.bytes().await?;
    let xml = String::from_utf8(bytes)
        .map_err(|_| field_error("nsfe_xml", "O XML deve estar em UTF-8 e ser bem formado."))?;
    Ok(Some(xml))
}

pub(super) async fn download_nsfe_xml(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let xml = invoicing::nsfe_xml(ctx.firm.id, id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(Download::new(format!("fatura-{id}-nsfe.xml"), xml.into_bytes())
        .content_type("application/xml; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

pub(super) async fn update_iss_settings(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let input: IssSettingsInput = request.validate().await?;
    let settings = invoicing::IssSettings {
        iss_rate_bps: parse_optional_rate(input.iss_rate_percent.as_deref(), "iss_rate_percent")?,
        iss_withheld: input.iss_withheld,
        iss_fixo: input.iss_fixo,
    };
    invoicing::save_iss_settings(&ctx.firm, &user, settings).await?;
    Ok(Redirect::to(tax_settings::PATH).with("status", "Configuração de ISS salva."))
}
