//! NFS-e preview, tax consistency & IBS/CBS guards, status summaries, encrypted XML retrieval,
//! and XML-sourced DANFSe view assembly (#439, ADR 0086).

use std::collections::BTreeMap;

use laravel::crypt::Encrypted;
use laravel::db;
use serde::Serialize;

use crate::support::br_documents::format_cnpj;

use super::custody::{FirmCertificateSummary, active_certificate_summary};
use super::danfse::DanfseView;
use super::issuance_queries::{STALE_INFLIGHT_SECS, recover_stale_sending_for_invoice};
use super::note_verify::parse_danfse_from_authorized_xml;
use super::provider::TestModeCapability;
use super::routing::{NfseProviderKind, ProviderRoute};
use super::settings::{FirmNfseSettings, get_settings};
use super::tax_checks::{collect_ibscbs_issues, collect_tax_consistency_issues};
use super::xml::TakerData;

/// Latest NFS-e document summary attached to an invoice row in the invoicing list.
#[derive(Clone, Debug, Serialize, db::FromRow)]
pub struct NfseDocumentSummary {
    pub id: i64,
    pub invoice_id: i64,
    pub provider: String,
    pub environment: String,
    pub status: String,
    pub dps_id: String,
    pub access_key: Option<String>,
    pub nfse_number: Option<String>,
    pub issued_at: Option<String>,
    pub rejection_code: Option<String>,
    pub rejection_message: Option<String>,
    pub rejection_guidance: Option<String>,
    pub cancelled_at: Option<String>,
    pub cancellation_reason_code: Option<String>,
    pub has_authorized_xml: bool,
    /// A `preparada` or `enviando` row older than `STALE_INFLIGHT_SECS`: its request died.
    pub is_stale: bool,
}

/// Complete human-review preview shown before issuing an NFS-e from an emitted invoice.
#[derive(Clone, Debug, Serialize)]
pub struct NfsePreview {
    pub invoice_id: i64,
    pub invoice_number: String,
    pub competence_month: String,
    pub environment: String,
    pub settings_revision: i64,
    pub is_same_id_resend: bool,
    pub provider_code: Option<String>,
    pub provider_label: Option<String>,
    pub test_mode_capability: Option<TestModeCapability>,
    pub route: ProviderRoute,
    pub issuer_name: String,
    pub issuer_cnpj: Option<String>,
    pub issuer_im: Option<String>,
    pub municipality_ibge: Option<String>,
    pub tax_regime_label: String,
    pub iss_fixo: bool,
    pub national_service_code: Option<String>,
    pub municipal_service_code: Option<String>,
    pub nbs_code: Option<String>,
    pub service_description: String,
    pub taker_name: String,
    pub taker_document_kind: Option<String>,
    pub taker_document_masked: Option<String>,
    pub service_gross_cents: String,
    pub expense_excluded_cents: String,
    pub iss_cents: String,
    pub irrf_cents: String,
    pub csrf_cents: String,
    pub net_cents: String,
    pub blocking_issues: Vec<String>,
    pub can_issue: bool,
}

#[derive(db::FromRow)]
pub(crate) struct InvoiceForNfse {
    pub id: i64,
    pub client_contact_id: i64,
    pub status: String,
    pub invoice_number: Option<String>,
    pub competence_month: String,
    pub service_description: Option<Encrypted<String>>,
    pub public_body_payer: bool,
    pub gross_cents: i64,
    pub expense_cents: i64,
    pub irrf_cents: i64,
    pub csrf_cents: i64,
    pub iss_cents: i64,
    pub has_recorded_nsfe: bool,
    pub client_name: String,
    pub client_email: Option<String>,
    pub firm_name: String,
    pub firm_legal_form: String,
    pub firm_tax_regime: String,
    pub firm_iss_fixo: bool,
    pub firm_iss_retention_bps: i32,
}

/// Returns a map of `invoice_id -> latest NfseDocumentSummary` for all firm invoices,
/// preferring a production document when both test and production records exist (B4).
pub async fn latest_documents_by_invoice(firm_id: i64) -> laravel::Result<BTreeMap<i64, NfseDocumentSummary>> {
    let rows = db::query!(
        "SELECT DISTINCT ON (invoice_id)
            id, invoice_id, provider, environment, status, dps_id, access_key, nfse_number,
            issued_at::text AS issued_at, rejection_code, rejection_message, rejection_guidance,
            cancelled_at::text AS cancelled_at, cancellation_reason_code,
            (authorized_xml_encrypted IS NOT NULL) AS has_authorized_xml,
            (status IN ('preparada', 'enviando')
             AND updated_at < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale
         FROM nfse_documents
         WHERE firm_id = {firm_id}
         ORDER BY invoice_id, (environment = 'producao') DESC, id DESC"
    )
    .select_as::<NfseDocumentSummary>()
    .await?;
    Ok(rows.into_iter().map(|row| (row.invoice_id, row)).collect())
}

/// Builds the full tax-field preview shown to a human before issuing an NFS-e.
pub async fn preview_for_invoice(firm_id: i64, invoice_id: i64) -> laravel::Result<NfsePreview> {
    recover_stale_sending_for_invoice(firm_id, invoice_id).await?;
    let inv = load_emitted_invoice(firm_id, invoice_id).await?;
    let settings = get_settings(firm_id).await?;
    let route = settings.resolve_route(&inv.firm_legal_form, super::SAO_PAULO_PROVIDER_AVAILABLE);
    let cert = active_certificate_summary(firm_id).await?;
    let taker = load_taker_data(
        firm_id,
        inv.client_contact_id,
        &inv.client_name,
        inv.client_email.as_deref(),
    )
    .await?;
    let env_doc = latest_doc_for_invoice_env(firm_id, invoice_id, &settings.environment).await?;
    let stale_prepared = env_doc.as_ref().is_some_and(|d| d.status == "preparada" && d.is_stale);
    let is_resend = env_doc.as_ref().is_some_and(|d| d.status == "nao_localizada") || stale_prepared;
    let doc_for_guard = if stale_prepared { None } else { env_doc.as_ref() };
    let blocking = collect_blocking_issues(&inv, &settings, &route, cert.as_ref(), taker.as_ref(), doc_for_guard);
    Ok(assemble_preview(
        &inv,
        &settings,
        route,
        taker.as_ref(),
        is_resend,
        blocking,
    ))
}

fn preview_provider_meta(route: &ProviderRoute) -> (Option<String>, Option<String>, Option<TestModeCapability>) {
    let kind = route.provider();
    (
        kind.map(|k| k.code().to_owned()),
        kind.map(|k| k.label_pt_br().to_owned()),
        kind.map(provider_test_capability),
    )
}

fn taker_preview_fields(taker: Option<&TakerData>) -> (Option<String>, Option<String>) {
    match taker {
        Some(t) => (
            Some(t.document_kind.clone()),
            Some(mask_tax_id(&t.document_kind, &t.document_digits)),
        ),
        None => (None, None),
    }
}

fn assemble_preview(
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
    route: ProviderRoute,
    taker: Option<&TakerData>,
    is_same_id_resend: bool,
    blocking: Vec<String>,
) -> NfsePreview {
    let mut preview = build_preview_shell(inv, settings, route);
    let (taker_kind, taker_masked) = taker_preview_fields(taker);
    preview.is_same_id_resend = is_same_id_resend;
    preview.can_issue = blocking.is_empty();
    preview.blocking_issues = blocking;
    preview.taker_document_kind = taker_kind;
    preview.taker_document_masked = taker_masked;
    preview.service_gross_cents = inv.gross_cents.to_string();
    preview.expense_excluded_cents = inv.expense_cents.to_string();
    preview.iss_cents = inv.iss_cents.to_string();
    preview.irrf_cents = inv.irrf_cents.to_string();
    preview.csrf_cents = inv.csrf_cents.to_string();
    preview.net_cents = (inv.gross_cents - inv.irrf_cents - inv.csrf_cents - inv.iss_cents).to_string();
    preview
}

fn build_preview_shell(inv: &InvoiceForNfse, settings: &FirmNfseSettings, route: ProviderRoute) -> NfsePreview {
    let (provider_code, provider_label, test_mode_capability) = preview_provider_meta(&route);
    NfsePreview {
        invoice_id: inv.id,
        invoice_number: inv.invoice_number.clone().unwrap_or_default(),
        competence_month: inv.competence_month[..7].to_owned(),
        environment: settings.environment.clone(),
        settings_revision: settings.revision,
        is_same_id_resend: false,
        provider_code,
        provider_label,
        test_mode_capability,
        route,
        issuer_name: inv.firm_name.clone(),
        issuer_cnpj: settings.cnpj.as_deref().map(format_cnpj),
        issuer_im: settings.municipal_registration.clone(),
        municipality_ibge: settings.municipality_ibge.clone(),
        tax_regime_label: regime_label(settings),
        iss_fixo: inv.firm_iss_fixo || settings.reg_esp_trib == "6",
        national_service_code: settings.national_service_code.clone(),
        municipal_service_code: settings.municipal_service_code.clone(),
        nbs_code: settings.nbs_code.clone(),
        service_description: resolved_service_description(inv),
        taker_name: inv.client_name.clone(),
        taker_document_kind: None,
        taker_document_masked: None,
        service_gross_cents: String::new(),
        expense_excluded_cents: String::new(),
        iss_cents: String::new(),
        irrf_cents: String::new(),
        csrf_cents: String::new(),
        net_cents: String::new(),
        can_issue: false,
        blocking_issues: Vec::new(),
    }
}

/// Returns decrypted authorized XML for an invoice's NFS-e document, scoped to `firm_id`.
pub async fn authorized_xml_for_invoice(firm_id: i64, invoice_id: i64) -> laravel::Result<Option<(String, String)>> {
    let row = db::query!(
        "SELECT COALESCE(nfse_number, dps_id) AS label, authorized_xml_encrypted
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id}
           AND authorized_xml_encrypted IS NOT NULL
         ORDER BY (environment = 'producao') DESC, id DESC LIMIT 1"
    )
    .select_one_as::<(String, Option<Encrypted<String>>)>()
    .await?;
    Ok(row.and_then(|(label, xml)| xml.map(|val| (label, val.as_str().to_owned()))))
}

/// Loads all fields needed to render the printable DANFSe directly from the stored authorized XML (M5).
pub async fn danfse_view_for_invoice(firm_id: i64, invoice_id: i64) -> laravel::Result<DanfseView> {
    let inv = load_invoice_any_issued(firm_id, invoice_id).await?;
    let doc = latest_doc_for_invoice(firm_id, invoice_id)
        .await?
        .filter(|d| matches!(d.status.as_str(), "autorizada" | "cancelada" | "cancelando"))
        .ok_or_else(|| laravel::abort(404))?;
    let xml = load_authorized_xml_by_doc_id(firm_id, doc.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    parse_danfse_from_authorized_xml(&xml, &doc, &inv.firm_name, &inv.client_name).map_err(|_| laravel::abort(500))
}

async fn load_authorized_xml_by_doc_id(firm_id: i64, doc_id: i64) -> laravel::Result<Option<String>> {
    let row =
        db::query!("SELECT authorized_xml_encrypted FROM nfse_documents WHERE firm_id = {firm_id} AND id = {doc_id}")
            .select_one_as::<(Option<Encrypted<String>>,)>()
            .await?;
    Ok(row.and_then(|(v,)| v.map(|enc| enc.as_str().to_owned())))
}

pub(crate) async fn load_emitted_invoice(firm_id: i64, invoice_id: i64) -> laravel::Result<InvoiceForNfse> {
    let inv = load_invoice_any_issued(firm_id, invoice_id).await?;
    if inv.status != "emitida" {
        return Err(laravel::abort(404));
    }
    Ok(inv)
}

async fn load_invoice_any_issued(firm_id: i64, invoice_id: i64) -> laravel::Result<InvoiceForNfse> {
    db::query!(
        "SELECT i.id, i.client_contact_id, i.status, i.invoice_number,
                i.competence_month::text AS competence_month,
                i.service_description, i.public_body_payer, i.gross_cents, i.expense_cents,
                i.irrf_cents, i.csrf_cents, i.iss_cents,
                (i.nsfe_number IS NOT NULL OR i.nsfe_issued_on IS NOT NULL OR i.nsfe_xml_encrypted IS NOT NULL) AS has_recorded_nsfe,
                c.name AS client_name, c.email AS client_email,
                f.name AS firm_name, f.legal_form AS firm_legal_form, f.tax_regime AS firm_tax_regime,
                f.iss_fixo AS firm_iss_fixo, f.iss_retention_bps AS firm_iss_retention_bps
         FROM invoices i
         JOIN contacts c ON c.firm_id = i.firm_id AND c.id = i.client_contact_id
         JOIN firms f ON f.id = i.firm_id
         WHERE i.firm_id = {firm_id} AND i.id = {invoice_id} AND i.status IN ('emitida', 'cancelada')"
    )
    .select_one_as::<InvoiceForNfse>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

pub(crate) async fn load_taker_data(
    firm_id: i64,
    contact_id: i64,
    name: &str,
    email: Option<&str>,
) -> laravel::Result<Option<TakerData>> {
    let row = db::query!(
        "SELECT document_kind, document_encrypted
         FROM finance_contact_documents
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .select_one_as::<(String, Encrypted<String>)>()
    .await?;
    Ok(row.map(|(kind, doc)| TakerData {
        document_kind: kind,
        document_digits: doc.as_str().to_owned(),
        name: name.to_owned(),
        email: email.map(str::to_owned),
    }))
}

pub(crate) async fn latest_doc_for_invoice(
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<Option<NfseDocumentSummary>> {
    db::query!(
        "SELECT id, invoice_id, provider, environment, status, dps_id, access_key, nfse_number,
                issued_at::text AS issued_at, rejection_code, rejection_message, rejection_guidance,
                cancelled_at::text AS cancelled_at, cancellation_reason_code,
                (authorized_xml_encrypted IS NOT NULL) AS has_authorized_xml,
                (status IN ('preparada', 'enviando')
                 AND updated_at < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id}
         ORDER BY (environment = 'producao') DESC, id DESC LIMIT 1"
    )
    .select_one_as::<NfseDocumentSummary>()
    .await
}

pub(crate) async fn latest_doc_for_invoice_env(
    firm_id: i64,
    invoice_id: i64,
    environment: &str,
) -> laravel::Result<Option<NfseDocumentSummary>> {
    db::query!(
        "SELECT id, invoice_id, provider, environment, status, dps_id, access_key, nfse_number,
                issued_at::text AS issued_at, rejection_code, rejection_message, rejection_guidance,
                cancelled_at::text AS cancelled_at, cancellation_reason_code,
                (authorized_xml_encrypted IS NOT NULL) AS has_authorized_xml,
                (status IN ('preparada', 'enviando')
                 AND updated_at < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision)) AS is_stale
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id} AND environment = {environment}
         ORDER BY id DESC LIMIT 1"
    )
    .select_one_as::<NfseDocumentSummary>()
    .await
}

pub(crate) fn resolved_service_description(inv: &InvoiceForNfse) -> String {
    if let Some(desc) = inv.service_description.as_ref().map(|v| v.as_str().trim())
        && !desc.is_empty()
    {
        return desc.to_owned();
    }
    let num = inv.invoice_number.as_deref().unwrap_or("");
    let comp = format!("{}/{}", &inv.competence_month[5..7], &inv.competence_month[..4]);
    format!("Servicos advocaticios conforme fatura {num} - competencia {comp}")
}

fn collect_blocking_issues(
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
    route: &ProviderRoute,
    cert: Option<&FirmCertificateSummary>,
    taker: Option<&TakerData>,
    doc: Option<&NfseDocumentSummary>,
) -> Vec<String> {
    let mut issues = Vec::new();
    if let ProviderRoute::Unsupported { reason } = route {
        issues.push(reason.clone());
    }
    if inv.gross_cents <= 0 {
        issues.push("Esta fatura não possui valor de honorários tributável para emissão de NFS-e.".to_owned());
    }
    if !settings.enabled {
        issues.push("A emissão eletrônica de NFS-e está desativada nas configurações do escritório.".to_owned());
    }
    if inv.has_recorded_nsfe && settings.environment == "producao" {
        issues.push(
            "Esta fatura já possui uma NFS-e registrada. Para emitir novamente, cancele primeiro a NFS-e eletrônica ativa ou utilize o registro manual existente."
                .to_owned(),
        );
    }
    check_required_firm_fields(settings, route.provider(), &mut issues);
    collect_tax_consistency_issues(inv, settings, &mut issues);
    collect_ibscbs_issues(inv, settings, route.provider(), &mut issues);
    check_cert_taker_and_doc(cert, taker, doc, &mut issues);
    issues
}

fn check_cert_taker_and_doc(
    cert: Option<&FirmCertificateSummary>,
    taker: Option<&TakerData>,
    doc: Option<&NfseDocumentSummary>,
    issues: &mut Vec<String>,
) {
    if cert.is_none() {
        issues.push("Cadastre um certificado e-CNPJ A1 ativo (com custódia habilitada) para o escritório.".to_owned());
    }
    if taker.is_none() {
        issues.push("Informe o CPF ou CNPJ do cliente (tomador) antes de emitir a NFS-e.".to_owned());
    }
    if let Some(existing) = doc
        && matches!(
            existing.status.as_str(),
            "preparada" | "enviando" | "autorizada" | "incerta" | "cancelando"
        )
    {
        issues.push(format!(
            "Já existe uma NFS-e em estado '{}' neste ambiente para esta fatura.",
            existing.status
        ));
    }
}

fn check_required_firm_fields(
    settings: &FirmNfseSettings,
    provider: Option<NfseProviderKind>,
    issues: &mut Vec<String>,
) {
    if settings.cnpj.as_deref().is_none_or(str::is_empty) {
        issues.push("Informe o CNPJ do escritório nas configurações de NFS-e.".to_owned());
    }
    if settings.dps_series.as_deref().is_none_or(str::is_empty) {
        issues.push("Informe a série da DPS/RPS nas configurações de NFS-e.".to_owned());
    }
    match provider {
        Some(NfseProviderKind::SefinNacional) => {
            if settings.national_service_code.as_deref().is_none_or(str::is_empty) {
                issues
                    .push("Informe o código de tributação nacional (6 dígitos) nas configurações de NFS-e.".to_owned());
            }
        }
        Some(NfseProviderKind::SaoPaulo) => {
            if settings.municipal_registration.as_deref().is_none_or(str::is_empty) {
                issues.push("Informe a Inscrição Municipal (CCM) nas configurações de NFS-e.".to_owned());
            }
            if settings.municipal_service_code.as_deref().is_none_or(str::is_empty) {
                issues.push("Informe o código de serviço municipal nas configurações de NFS-e.".to_owned());
            }
        }
        None => {}
    }
}

fn provider_test_capability(kind: NfseProviderKind) -> TestModeCapability {
    match kind {
        NfseProviderKind::SefinNacional => TestModeCapability::Sandbox,
        NfseProviderKind::SaoPaulo => TestModeCapability::ValidateOnly,
    }
}

fn regime_label(settings: &FirmNfseSettings) -> String {
    match (settings.op_simp_nac.as_deref(), settings.reg_esp_trib.as_str()) {
        (Some("3"), _) => "Simples Nacional (ME/EPP)".to_owned(),
        (Some("1"), "6") => "Não Optante — Sociedade de Profissionais (ISS fixo)".to_owned(),
        (Some("1"), _) => "Não Optante (Lucro Presumido / Real)".to_owned(),
        _ => "Não configurado".to_owned(),
    }
}

fn mask_tax_id(kind: &str, digits: &str) -> String {
    if kind == "cnpj" {
        return format_cnpj(digits);
    }
    if digits.len() == 11 {
        return format!("***.***.***-{}", &digits[9..]);
    }
    "***".to_owned()
}
