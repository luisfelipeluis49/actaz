//! HTTP handlers for firm e-CNPJ A1 custody, agnostic NFS-e settings, per-firm routing, preview,
//! preview-bound human-confirmed issuance, uncertain/cancel reconciliation, cancellation, XML download,
//! and XML-sourced DANFSe PDF (#439, ADR 0086).

use std::sync::Arc;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::prelude::*;

use crate::http::handlers::adm::tax_settings;
use crate::http::handlers::law::secure_upload::{self, SecureMultipartRequest};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmUser, User};
use crate::services::certificates::SecretBytes;
use crate::services::nfse::{
    self, ClientAddress, ClientDetails, EnrollFirmCertInput, FixedIssForm, GovernmentPurchase, MAX_FIRM_PFX_BYTES,
    NfseProvider, NoteAnswers, PreviewConfirmation, ProviderRoute, SAO_PAULO_PROVIDER_AVAILABLE,
    resolve_provider_instance,
};
use crate::services::payments;
use crate::services::pdf::{self, PdfRenderer};

use super::nfse_settings_form::{NfseSettingsInput, into_settings_input};
use super::{PATH, field_error, nfse_messages, yes_or_no};

#[laravel::input]
#[validate(authenticated)]
pub(super) struct FirmCertOptInInput {
    pub enabled: bool,
    pub acknowledged: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct TakerDocumentInput {
    pub document_kind: String,
    pub document: String,
}

/// Client data that a note may need beyond the document. Blank fields keep what is stored.
#[laravel::input]
#[validate(authenticated)]
pub(super) struct ClientDetailsInput {
    /// `sim`, `nao`, or blank.
    pub personal_use: Option<String>,
    /// See `ClientDetails::set_payer`.
    pub public_body_level: Option<String>,
    /// `sim`, `nao`, or blank.
    pub csll_agreement: Option<String>,
    pub address_street: Option<String>,
    pub address_number: Option<String>,
    pub address_complement: Option<String>,
    pub address_district: Option<String>,
    pub address_city_ibge: Option<String>,
    pub address_state: Option<String>,
    pub address_postal_code: Option<String>,
}

/// Echoes the previewed environment, amounts, and settings revision so confirmation cannot drift (H5).
#[laravel::input]
#[validate(authenticated)]
pub(super) struct IssueNfseInput {
    pub environment: String,
    pub settings_revision: i64,
    pub service_gross_cents: String,
    pub iss_cents: String,
    pub irrf_cents: String,
    pub csll_cents: String,
    pub csrf_cents: String,
    pub taker_digest: String,
    pub purchase_kind: Option<String>,
    pub purchase_reference: Option<String>,
    /// The answers the confirmed preview was calculated for.
    pub service_date: Option<String>,
    pub fixed_iss_form: Option<String>,
    pub late_notice_seen: Option<bool>,
}

/// See `NoteAnswers`.
#[laravel::query]
pub(super) struct PreviewQuery {
    service_date: Option<String>,
    fixed_iss_form: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct QueryNfseInput {
    pub document_id: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct CancelNfseInput {
    pub reason_code: String,
    #[validate(required.message("A justificativa do cancelamento deve ter entre 15 e 255 caracteres."))]
    pub reason_text: String,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct ResolveConflictInput {
    #[validate(required.message("Informe uma justificativa entre 15 e 255 caracteres."))]
    pub reason_text: String,
    pub confirm_not_ours: Option<bool>,
}

pub(super) fn routes(route: &mut Router) {
    route.patch("/erp/financeiro/faturamento/nfse/configuracoes", update_nfse_settings);
    route.post(
        "/erp/financeiro/faturamento/nfse/certificado/opt-in",
        update_firm_cert_opt_in,
    );
    route.post("/erp/financeiro/faturamento/nfse/certificado", enroll_firm_certificate);
    route.delete(
        "/erp/financeiro/faturamento/nfse/certificado/{cert_id}",
        revoke_firm_certificate,
    );
    route.post(
        "/erp/financeiro/faturamento/{id}/nfse/tomador-documento",
        save_taker_document,
    );
    route.post(
        "/erp/financeiro/faturamento/{id}/nfse/tomador-dados",
        save_client_details,
    );
    route.get("/erp/financeiro/faturamento/{id}/nfse/previa", preview_nfse);
    route.post("/erp/financeiro/faturamento/{id}/nfse/emissao", issue_nfse);
    route.post("/erp/financeiro/faturamento/{id}/nfse/consulta", query_nfse);
    route.post("/erp/financeiro/faturamento/{id}/nfse/conflito", resolve_nfse_conflict);
    route.post("/erp/financeiro/faturamento/{id}/nfse/cancelamento", cancel_nfse);
    route.get("/erp/financeiro/faturamento/{id}/nfse/danfse", download_nfse_danfse);
    route.get(
        "/erp/financeiro/faturamento/{id}/nfse/xml",
        download_authorized_nfse_xml,
    );
}

pub(super) async fn update_nfse_settings(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<NfseSettingsInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let payload = into_settings_input(input)?;
    ensure_production_released(ctx.firm.id, &payload.environment, "environment")?;
    nfse::save_settings(&ctx.firm, &user, payload).await?;
    Ok(Redirect::to(tax_settings::PATH).with("status", "Configurações de emissão de NFS-e salvas."))
}

pub(super) async fn update_firm_cert_opt_in(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<FirmCertOptInInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    nfse::set_firm_cert_custody(&ctx.firm, &user, input.enabled, input.acknowledged).await?;
    let msg = if input.enabled {
        "Custódia do certificado e-CNPJ A1 habilitada para o escritório."
    } else {
        "Custódia do certificado e-CNPJ A1 desabilitada para o escritório."
    };
    Ok(Redirect::to(tax_settings::PATH).with("status", msg))
}

pub(super) async fn enroll_firm_certificate(
    Authenticated(user): Authenticated<User>,
    request: SecureMultipartRequest,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut upload = secure_upload::parse(request, "pfx", MAX_FIRM_PFX_BYTES).await?;
    let pfx_bytes = SecretBytes::new(std::mem::take(&mut upload.bytes));
    let pin = SecretBytes::from_string(upload.fields.remove("pin").unwrap_or_default());
    let consent_accepted = matches!(
        upload.fields.get("consent_accepted").map(|v| v.trim()),
        Some("true" | "1" | "on")
    );
    nfse::enroll_firm_ecnpj(
        &ctx.firm,
        &user,
        EnrollFirmCertInput {
            label: upload.fields.remove("label").unwrap_or_default(),
            pfx_bytes,
            pin,
            consent_accepted,
            consent_version: upload
                .fields
                .remove("consent_version")
                .unwrap_or_else(|| "v1".to_owned()),
        },
    )
    .await?;
    Ok(Redirect::to(tax_settings::PATH).with("status", "Certificado e-CNPJ A1 cadastrado em custódia criptografada."))
}

pub(super) async fn revoke_firm_certificate(
    Authenticated(user): Authenticated<User>,
    Params(cert_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    nfse::revoke_firm_certificate(&ctx.firm, cert_id, &user).await?;
    Ok(Redirect::to(tax_settings::PATH).with(
        "status",
        "Certificado e-CNPJ A1 revogado e material criptográfico removido.",
    ))
}

pub(super) async fn save_taker_document(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<TakerDocumentInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let contact_id = invoice_client(ctx.firm.id, id).await?;
    let member = FirmUser::active_in_firm(user.id, ctx.firm.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    payments::save_payer_document(
        ctx.firm.id,
        contact_id,
        &input.document_kind,
        &input.document,
        member.id,
        user.id,
    )
    .await?;
    Ok(Redirect::to(PATH).with("status", "CPF/CNPJ do tomador salvo para emissão de NFS-e."))
}

async fn invoice_client(firm_id: i64, invoice_id: i64) -> laravel::Result<i64> {
    db::query!(
        "SELECT client_contact_id FROM invoices WHERE firm_id = {firm_id} AND id = {invoice_id} AND status = 'emitida'"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

pub(super) async fn save_client_details(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ClientDetailsInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let contact_id = invoice_client(ctx.firm.id, id).await?;
    let personal_use = yes_or_no("personal_use", input.personal_use.as_deref())?;
    let csll_agreement = yes_or_no("csll_agreement", input.csll_agreement.as_deref())?;
    let address = ClientAddress {
        street: input.address_street.unwrap_or_default(),
        number: input.address_number.unwrap_or_default(),
        complement: input.address_complement.unwrap_or_default(),
        district: input.address_district.unwrap_or_default(),
        city_ibge: input.address_city_ibge.unwrap_or_default(),
        state: input.address_state.unwrap_or_default(),
        postal_code: input.address_postal_code.unwrap_or_default(),
    };
    let mut details = ClientDetails {
        address: Some(address),
        personal_use,
        ..ClientDetails::default()
    };
    details.set_payer(input.public_body_level.as_deref(), csll_agreement)?;
    nfse::save_client_details(ctx.firm.id, contact_id, user.id, details).await?;
    Ok(Redirect::to(PATH).with("status", "Dados do cliente salvos para a NFS-e."))
}

pub(super) async fn preview_nfse(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Query(query): Query<PreviewQuery>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let answers = note_answers(query.service_date.as_deref(), query.fixed_iss_form.as_deref())?;
    let preview = nfse::preview_with_answers(ctx.firm.id, id, &answers).await?;
    Ok(Json(preview)
        .with_header("cache-control", "private, no-store")
        .into_response())
}

pub(super) async fn issue_nfse(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<IssueNfseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let confirmation = parse_preview_confirmation(&input)?;
    let provider = resolve_firm_provider(ctx.firm.id).await?;
    let doc = nfse::issue_for_invoice(ctx.firm.id, id, &user, &confirmation, provider.as_ref()).await?;
    Ok(Redirect::to(PATH).with("status", nfse_messages::after_issue(&doc)))
}

fn parse_preview_confirmation(input: &IssueNfseInput) -> laravel::Result<PreviewConfirmation> {
    let parse = |raw: &str| {
        raw.trim().parse::<i64>().map_err(|_| {
            field_error(
                "preview",
                "Dados da prévia inválidos. Recarregue a prévia antes de emitir.",
            )
        })
    };
    Ok(PreviewConfirmation {
        environment: input.environment.trim().to_owned(),
        settings_revision: input.settings_revision,
        service_gross_cents: parse(&input.service_gross_cents)?,
        iss_cents: parse(&input.iss_cents)?,
        irrf_cents: parse(&input.irrf_cents)?,
        csll_cents: parse(&input.csll_cents)?,
        csrf_cents: parse(&input.csrf_cents)?,
        taker_digest: input.taker_digest.trim().to_owned(),
        purchase: GovernmentPurchase::parse(input.purchase_kind.as_deref(), input.purchase_reference.as_deref())?,
        answers: note_answers(input.service_date.as_deref(), input.fixed_iss_form.as_deref())?,
        late_notice_seen: input.late_notice_seen.unwrap_or(false),
    })
}

/// A blank field is no answer. The rules of the provider judge the day.
fn note_answers(service_date: Option<&str>, fixed_iss_form: Option<&str>) -> laravel::Result<NoteAnswers> {
    let filled = |raw: Option<&str>| raw.map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
    let form = filled(fixed_iss_form)
        .map(|raw| {
            FixedIssForm::parse(&raw)
                .ok_or_else(|| field_error("preview", "Escolha uma das formas de enviar a alíquota."))
        })
        .transpose()?;
    Ok(NoteAnswers {
        service_date: filled(service_date),
        fixed_iss_form: form,
    })
}

pub(super) async fn query_nfse(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<QueryNfseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let doc = nfse::reconcile_uncertain_for(ctx.firm.id, id, input.document_id, &user).await?;
    Ok(Redirect::to(PATH).with("status", nfse_messages::after_lookup(&doc)))
}

pub(super) async fn resolve_nfse_conflict(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<ResolveConflictInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let confirm_not_ours = input.confirm_not_ours.unwrap_or(false);
    nfse::resolve_identity_conflict(&ctx.firm, id, &input.reason_text, confirm_not_ours, &user).await?;
    Ok(Redirect::to(PATH).with(
        "status",
        "Tentativa com conflito encerrada. Configure uma série exclusiva de DPS/RPS que nenhum outro sistema utilize antes de emitir nova NFS-e.",
    ))
}

pub(super) async fn cancel_nfse(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<CancelNfseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let (doc, outcome) =
        nfse::request_cancellation(ctx.firm.id, id, &input.reason_code, &input.reason_text, &user).await?;
    Ok(Redirect::to(PATH).with("status", nfse_messages::after_cancellation(&doc, outcome)))
}

pub(super) async fn download_nfse_danfse(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    renderer: Inject<dyn PdfRenderer>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let document = nfse::printable_document_for_invoice(ctx.firm.id, id).await?;
    let bytes = pdf::render(&*renderer, document).await?;
    Ok(Download::new(format!("nfse-{id}.pdf"), bytes)
        .content_type("application/pdf")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

pub(super) async fn download_authorized_nfse_xml(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::view, ctx.firm.id).await?;
    let (label, xml) = nfse::authorized_xml_for_invoice(ctx.firm.id, id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(Download::new(format!("nfse-{label}.xml"), xml.into_bytes())
        .content_type("application/xml; charset=utf-8")
        .with_headers([
            ("cache-control", "private, no-store"),
            ("x-content-type-options", "nosniff"),
        ])
        .into_response())
}

fn ensure_production_released(firm_id: i64, environment: &str, field: &str) -> laravel::Result<()> {
    if environment == "producao" && !nfse::production_released(firm_id) {
        return Err(field_error(field, nfse::PRODUCTION_NOT_RELEASED_MESSAGE));
    }
    Ok(())
}

async fn resolve_firm_provider(firm_id: i64) -> laravel::Result<Arc<dyn NfseProvider>> {
    let legal_form = db::query!("SELECT legal_form FROM firms WHERE id = {firm_id}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let settings = nfse::get_settings(firm_id).await?;
    ensure_production_released(firm_id, &settings.environment, "nfse")?;
    match settings.resolve_route(&legal_form, SAO_PAULO_PROVIDER_AVAILABLE) {
        ProviderRoute::Resolved { provider, .. } => resolve_provider_instance(firm_id, provider)
            .ok_or_else(|| field_error("nfse", "O provedor selecionado ainda não está disponível nesta versão.")),
        ProviderRoute::Unsupported { reason } => Err(field_error("nfse", &reason)),
    }
}
