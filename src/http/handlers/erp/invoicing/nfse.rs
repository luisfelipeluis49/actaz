//! HTTP handlers for firm e-CNPJ A1 custody, agnostic NFS-e settings, per-firm routing, preview,
//! preview-bound human-confirmed issuance, uncertain/cancel reconciliation, cancellation, XML download,
//! and XML-sourced DANFSe PDF (#439, ADR 0086).

use std::sync::Arc;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Download;
use laravel::prelude::*;

use crate::http::handlers::law::secure_upload::{self, SecureMultipartRequest};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{FinancePolicy, FirmUser, User};
use crate::services::certificates::SecretBytes;
use crate::services::nfse::{
    self, ClientAddress, EnrollFirmCertInput, MAX_FIRM_PFX_BYTES, NfseProvider, PreviewConfirmation, ProviderRoute,
    SAO_PAULO_PROVIDER_AVAILABLE, UpdateNfseSettingsInput, resolve_provider_instance,
};
use crate::services::payments;
use crate::services::pdf::{self, PdfRenderer};

use super::{PATH, field_error, parse_iss_retention_percent};

#[laravel::input]
#[validate(authenticated)]
pub(super) struct FirmCertOptInInput {
    pub enabled: bool,
    pub acknowledged: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct NfseSettingsInput {
    pub enabled: bool,
    pub environment: String,
    pub confirm_production: bool,
    pub cnpj: Option<String>,
    pub municipal_registration: Option<String>,
    pub municipality_ibge: Option<String>,
    pub municipality_convenio: Option<String>,
    pub formerly_simples_migrated: Option<bool>,
    pub op_simp_nac: Option<String>,
    pub reg_ap_trib_sn: Option<String>,
    pub reg_esp_trib: Option<String>,
    pub national_service_code: Option<String>,
    pub municipal_service_code: Option<String>,
    pub nbs_code: Option<String>,
    pub ibscbs_c_ind_op: Option<String>,
    pub ibscbs_cst: Option<String>,
    pub ibscbs_c_class_trib: Option<String>,
    pub iss_rate_percent: Option<String>,
    pub rps_taxation: Option<String>,
    pub own_pis_rate_percent: Option<String>,
    pub own_cofins_rate_percent: Option<String>,
    pub dps_series: Option<String>,
    pub next_dps_number: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct TakerDocumentInput {
    pub document_kind: String,
    pub document: String,
}

/// Client data that only some cities ask for. Blank fields keep what is stored.
#[laravel::input]
#[validate(authenticated)]
pub(super) struct ClientDetailsInput {
    /// `sim`, `nao`, or blank.
    pub personal_use: Option<String>,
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
    pub csrf_cents: String,
    pub taker_digest: String,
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
    pub reason_text: String,
}

#[laravel::input]
#[validate(authenticated)]
pub(super) struct ResolveConflictInput {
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
    Ok(Redirect::to(PATH).with("status", "Configurações de emissão de NFS-e salvas."))
}

fn parse_optional_rate(raw: Option<&str>, field: &str) -> laravel::Result<Option<i32>> {
    let Some(raw) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    parse_iss_retention_percent(raw)
        .map(Some)
        .ok_or_else(|| field_error(field, "Informe uma alíquota válida (ex.: 2,00)."))
}

fn into_settings_input(input: NfseSettingsInput) -> laravel::Result<UpdateNfseSettingsInput> {
    let iss_rate_bps = parse_optional_rate(input.iss_rate_percent.as_deref(), "iss_rate_percent")?;
    let own_pis_rate_bps = parse_optional_rate(input.own_pis_rate_percent.as_deref(), "own_pis_rate_percent")?;
    let own_cofins_rate_bps = parse_optional_rate(input.own_cofins_rate_percent.as_deref(), "own_cofins_rate_percent")?;
    Ok(UpdateNfseSettingsInput {
        enabled: input.enabled,
        environment: input.environment,
        confirm_production: input.confirm_production,
        cnpj: input.cnpj,
        municipal_registration: input.municipal_registration,
        municipality_ibge: input.municipality_ibge,
        municipality_convenio: input.municipality_convenio.unwrap_or_else(|| "desconhecido".to_owned()),
        formerly_simples_migrated: input.formerly_simples_migrated.unwrap_or(false),
        op_simp_nac: input.op_simp_nac,
        reg_ap_trib_sn: input.reg_ap_trib_sn,
        reg_esp_trib: input.reg_esp_trib.unwrap_or_else(|| "0".to_owned()),
        national_service_code: input.national_service_code,
        municipal_service_code: input.municipal_service_code,
        nbs_code: input.nbs_code,
        ibscbs_c_ind_op: input.ibscbs_c_ind_op,
        ibscbs_cst: input.ibscbs_cst,
        ibscbs_c_class_trib: input.ibscbs_c_class_trib,
        iss_rate_bps,
        rps_taxation: input.rps_taxation,
        own_pis_rate_bps,
        own_cofins_rate_bps,
        dps_series: input.dps_series,
        next_dps_number: input.next_dps_number,
    })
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
    Ok(Redirect::to(PATH).with("status", msg))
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
    Ok(Redirect::to(PATH).with("status", "Certificado e-CNPJ A1 cadastrado em custódia criptografada."))
}

pub(super) async fn revoke_firm_certificate(
    Authenticated(user): Authenticated<User>,
    Params(cert_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    nfse::revoke_firm_certificate(&ctx.firm, cert_id, &user).await?;
    Ok(Redirect::to(PATH).with(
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
    let personal_use = match input.personal_use.as_deref().map(str::trim) {
        Some("sim") => Some(true),
        Some("nao") => Some(false),
        None | Some("") => None,
        Some(_) => return Err(field_error("personal_use", "Responda sim ou não.")),
    };
    let address = ClientAddress {
        street: input.address_street.unwrap_or_default(),
        number: input.address_number.unwrap_or_default(),
        complement: input.address_complement.unwrap_or_default(),
        district: input.address_district.unwrap_or_default(),
        city_ibge: input.address_city_ibge.unwrap_or_default(),
        state: input.address_state.unwrap_or_default(),
        postal_code: input.address_postal_code.unwrap_or_default(),
    };
    nfse::save_client_details(ctx.firm.id, contact_id, user.id, Some(address), personal_use).await?;
    Ok(Redirect::to(PATH).with("status", "Dados do cliente salvos para a NFS-e."))
}

pub(super) async fn preview_nfse(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(FinancePolicy::manage, ctx.firm.id).await?;
    let preview = nfse::preview_for_invoice(ctx.firm.id, id).await?;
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
    let msg = match doc.status.as_str() {
        "autorizada" if doc.environment == "homologacao" => {
            "NFS-e de teste autorizada em Homologação (SEM VALOR FISCAL; a fatura real não foi alterada)."
        }
        "autorizada" if doc.invoice_out_of_sync => {
            "NFS-e autorizada e salva, mas o espelho na fatura aguarda sincronização (verifique a data de emissão no XML autorizado)."
        }
        "autorizada" => "NFS-e autorizada com sucesso pela autoridade fiscal.",
        "validada_teste" => "Envio validado em modo de teste (SEM VALOR FISCAL): nenhuma nota fiscal foi criada.",
        "incerta" => {
            "Resultado incerto na transmissão. Consulte o resultado na autoridade fiscal antes de qualquer nova ação."
        }
        _ => "A autoridade fiscal rejeitou a NFS-e. Veja o motivo e como corrigir na fatura.",
    };
    Ok(Redirect::to(PATH).with("status", msg))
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
        csrf_cents: parse(&input.csrf_cents)?,
        taker_digest: input.taker_digest.trim().to_owned(),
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
    let msg = match doc.status.as_str() {
        "autorizada" if doc.invoice_out_of_sync => {
            "Consulta concluída: a NFS-e autorizada foi salva, mas o espelho na fatura aguarda sincronização (verifique a data de emissão no XML autorizado)."
        }
        "autorizada" if doc.environment == "homologacao" => {
            "Consulta concluída: a NFS-e de teste foi confirmada em Homologação (SEM VALOR FISCAL; a fatura real não foi alterada)."
        }
        "autorizada" => "Consulta concluída: a NFS-e autorizada foi confirmada e sincronizada com a fatura.",
        "cancelada" => "Consulta concluída: o cancelamento foi confirmado pela autoridade fiscal.",
        "nao_localizada" => {
            "A consulta não localizou a nota. Isso não comprova que ela não exista. Abra a prévia para reenviar o mesmo pedido assinado."
        }
        "cancelando" => {
            "A autoridade fiscal ainda não confirmou o cancelamento, e isso não comprova recusa. A nota permanece em 'Cancelamento pendente'."
        }
        _ => "A autoridade fiscal ainda não confirmou o resultado; a nota permanece em 'NFS-e incerta'.",
    };
    Ok(Redirect::to(PATH).with("status", msg))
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
    let doc = nfse::cancel_authorized(ctx.firm.id, id, &input.reason_code, &input.reason_text, &user).await?;
    let msg = if doc.status == "cancelando" {
        "Resposta do cancelamento não recebida. A nota está em 'cancelando'; consulte o resultado antes de cancelar a fatura ou reemitir."
    } else {
        "NFS-e cancelada na autoridade fiscal. Agora você pode cancelar a fatura ou emitir nova NFS-e se desejar."
    };
    Ok(Redirect::to(PATH).with("status", msg))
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
