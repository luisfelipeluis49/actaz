//! NFS-e preview and tax consistency & IBS/CBS guards (#439, ADR 0086).

use hmac::{Hmac, KeyInit, Mac};
use laravel::crypt::{self, Encrypted};
use laravel::db;
use serde::Serialize;
use sha2::Sha256;

use crate::support::br_documents::format_cnpj;

use super::client_details::{ClientDetails, ClientRow};
use super::contract::{ClientQuestions, EmissionCheck, PreviewLine, WithheldTaxes};
use super::custody::{FirmCertificateSummary, active_certificate_summary};
use super::fee_split::FeeSplit;
use super::issuance::current_sao_paulo_iso;
use super::issuance_history::second_note_risk;
use super::issuance_queries::recover_stale_sending_for_invoice;
pub use super::preview_docs::{
    NfseDocumentSummary, authorized_xml_for_invoice, latest_documents_by_invoice, latest_test_documents_by_invoice,
    nfse_status_label_pt_br, printable_document_for_invoice,
};
pub(crate) use super::preview_docs::{latest_doc_for_invoice_env, load_doc_summary_by_id};
use super::provider::{NfseProvider, TestModeCapability};
use super::routing::ProviderRoute;
use super::settings::{FirmNfseSettings, get_settings};
use super::tax_checks::{collect_competence_issues, collect_tax_consistency_issues};
use super::tax_start::{TaxStart, tax_start};
use super::xml::TakerData;

type HmacSha256 = Hmac<Sha256>;
const TAKER_DIGEST_DOMAIN: &[u8] = b"actaz:nfse:taker-digest:v1";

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
    pub taker_digest: String,
    #[serde(flatten)]
    pub amounts: PreviewAmounts,
    /// The fee as service value, CBS and IBS, when the provider's note states them apart.
    pub fee_split: Option<FeeSplitView>,
    /// Values the provider computes or sends on its own, shown before the human confirms.
    pub provider_lines: Vec<PreviewLine>,
    /// Stored client details, present only when the provider asks for them.
    pub client_details: Option<ClientDetails>,
    pub client_questions: ClientQuestions,
    /// True when the draft checkbox is ticked or the client's stored `public_body_level` names a government.
    pub public_body_payer: bool,
    pub blocking_issues: Vec<String>,
    pub can_issue: bool,
}

/// What the invoice asks for and what the client withholds, in cents.
#[derive(Clone, Debug, Serialize)]
pub struct PreviewAmounts {
    pub service_gross_cents: String,
    pub expense_excluded_cents: String,
    pub iss_cents: String,
    /// Always present, because the confirmation sends it back.
    pub irrf_cents: String,
    /// `false` when `irrf_cents` is zero only because a typed amount replaces the IRRF.
    pub irrf_calculated: bool,
    pub csll_cents: String,
    pub csrf_cents: String,
    pub net_cents: String,
    /// `false` when `csll_cents` is zero only because the invoice is older than the rules ActaZ knows.
    pub contributions_calculated: bool,
    /// Federal taxes that a person typed. The note cannot carry them, so the invoice is refused.
    pub typed_withheld_cents: Option<String>,
}

impl From<&InvoiceForNfse> for PreviewAmounts {
    fn from(inv: &InvoiceForNfse) -> Self {
        Self {
            service_gross_cents: inv.gross_cents.to_string(),
            expense_excluded_cents: inv.expense_cents.to_string(),
            iss_cents: inv.iss_cents.to_string(),
            irrf_cents: inv.irrf_cents.to_string(),
            irrf_calculated: inv.irrf_calculated,
            csll_cents: inv.csll_cents.to_string(),
            csrf_cents: inv.csrf_cents.to_string(),
            net_cents: (inv.gross_cents - inv.withheld_cents()).to_string(),
            contributions_calculated: inv.contributions_calculated,
            typed_withheld_cents: inv.typed_withheld_cents.map(|cents| cents.to_string()),
        }
    }
}

/// `FeeSplit` for the screen, in cents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FeeSplitView {
    pub service_cents: String,
    pub cbs_cents: String,
    pub ibs_cents: String,
    pub total_cents: String,
    /// Cents of the fee that no service value can reach; `0` for most amounts.
    pub shortfall_cents: String,
}

impl From<FeeSplit> for FeeSplitView {
    fn from(split: FeeSplit) -> Self {
        Self {
            service_cents: split.service_cents.to_string(),
            cbs_cents: split.cbs_cents.to_string(),
            ibs_cents: split.ibs_cents().to_string(),
            total_cents: split.total_cents().to_string(),
            shortfall_cents: split.shortfall_cents().to_string(),
        }
    }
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
    /// `false` when a typed amount replaces the IRRF.
    pub irrf_calculated: bool,
    pub csll_cents: i64,
    pub csrf_cents: i64,
    pub iss_cents: i64,
    /// Rate the invoice was issued with; `None` for an older invoice or one without withheld ISS.
    pub iss_rate_bps: Option<i32>,
    /// `false` when ActaZ did not calculate the withheld PIS, COFINS and CSLL of this invoice.
    pub contributions_calculated: bool,
    /// Federal taxes withheld by the client, as a person typed them.
    pub typed_withheld_cents: Option<i64>,
    pub has_recorded_nsfe: bool,
    pub client_name: String,
    pub client_email: Option<String>,
    pub firm_name: String,
    pub firm_legal_form: String,
    pub firm_tax_regime: String,
    pub firm_iss_fixo: bool,
}

impl InvoiceForNfse {
    /// Everything the client withholds from the fee, calculated or typed.
    pub(super) fn withheld_cents(&self) -> i64 {
        let calculated = self.irrf_cents + self.csll_cents + self.csrf_cents + self.iss_cents;
        calculated + self.typed_withheld_cents.unwrap_or(0)
    }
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
    let provider = route
        .provider()
        .and_then(|kind| super::resolve_provider_instance(firm_id, kind));
    let (description, now) = (resolved_service_description(&inv), current_sao_paulo_iso());
    let dates = (now.as_str(), tax_start().await?);
    let check = EmissionCheck {
        resends_stored_request: is_resend && !stale_prepared,
        ..emission_check(&inv, &settings, taker.as_ref(), &description, dates)
    };
    let mut blocking = collect_blocking_issues(&inv, &check, &route, cert.as_ref(), doc_for_guard);
    blocking.extend(second_note_risk(firm_id, invoice_id, &settings.environment).await?);
    if let Some(provider) = provider.as_deref() {
        blocking.extend(provider.emission_issues(&check));
    }
    let mut preview = assemble_preview(&inv, &settings, route, taker.as_ref(), is_resend, blocking)?;
    if let Some(provider) = provider.as_deref() {
        add_provider_answers(&mut preview, provider, &check);
    }
    Ok(preview)
}

/// What the resolved provider adds to the preview: its own values, and the questions about the client.
fn add_provider_answers(preview: &mut NfsePreview, provider: &dyn NfseProvider, check: &EmissionCheck<'_>) {
    preview.provider_lines = provider.preview_lines(check);
    preview.test_mode_capability = Some(provider.test_mode_capability());
    if check.resends_stored_request {
        return;
    }
    preview.fee_split = provider.fee_split(check).map(FeeSplitView::from);
    let questions = provider.client_questions(check);
    preview.client_questions = questions;
    preview.client_details = check.taker.filter(|_| questions.about_client()).map(TakerData::details);
}

/// The invoice as a provider's rules read it. A resend and the answer about a government purchase are added by the
/// caller that knows them.
pub(super) fn emission_check<'a>(
    inv: &'a InvoiceForNfse,
    settings: &'a FirmNfseSettings,
    taker: Option<&'a TakerData>,
    description: &'a str,
    (now_iso, start): (&'a str, TaxStart),
) -> EmissionCheck<'a> {
    EmissionCheck {
        settings,
        taker,
        competence_date: inv.competence_month.get(..10).unwrap_or_default(),
        issue_date: now_iso.get(..10).unwrap_or_default(),
        start,
        public_body_payer: crate::services::invoicing::is_public_body_payer(
            inv.public_body_payer,
            taker.and_then(TakerData::public_level),
        ),
        service_description: description,
        service_gross_cents: inv.gross_cents,
        withheld: WithheldTaxes {
            iss_cents: inv.iss_cents,
            irrf_cents: inv.irrf_cents,
            csll_cents: inv.csll_cents,
            csrf_cents: inv.csrf_cents,
        },
        fixed_iss: inv.firm_iss_fixo || settings.reg_esp_trib == "6",
        purchase: None,
        resends_stored_request: false,
    }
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
) -> laravel::Result<NfsePreview> {
    let mut preview = build_preview_shell(inv, settings, route);
    let (taker_kind, taker_masked) = taker_preview_fields(taker);
    preview.is_same_id_resend = is_same_id_resend;
    preview.can_issue = blocking.is_empty();
    preview.blocking_issues = blocking;
    preview.taker_document_kind = taker_kind;
    preview.taker_document_masked = taker_masked;
    preview.taker_digest = compute_taker_digest(&inv.client_name, taker)?;
    preview.public_body_payer = crate::services::invoicing::is_public_body_payer(
        inv.public_body_payer,
        taker.and_then(TakerData::public_level),
    );
    Ok(preview)
}

fn build_preview_shell(inv: &InvoiceForNfse, settings: &FirmNfseSettings, route: ProviderRoute) -> NfsePreview {
    NfsePreview {
        invoice_id: inv.id,
        invoice_number: inv.invoice_number.clone().unwrap_or_default(),
        competence_month: inv.competence_month[..7].to_owned(),
        environment: settings.environment.clone(),
        settings_revision: settings.revision,
        is_same_id_resend: false,
        provider_code: route.provider().map(|kind| kind.code().to_owned()),
        provider_label: route.provider().map(|kind| kind.label_pt_br().to_owned()),
        test_mode_capability: None,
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
        taker_digest: String::new(),
        amounts: inv.into(),
        fee_split: None,
        provider_lines: Vec::new(),
        client_details: None,
        client_questions: ClientQuestions::default(),
        public_body_payer: false,
        can_issue: false,
        blocking_issues: Vec::new(),
    }
}

pub(crate) async fn load_emitted_invoice(firm_id: i64, invoice_id: i64) -> laravel::Result<InvoiceForNfse> {
    let inv = load_invoice_any_issued(firm_id, invoice_id).await?;
    if inv.status != "emitida" {
        return Err(laravel::abort(404));
    }
    Ok(inv)
}

pub(super) async fn load_invoice_any_issued(firm_id: i64, invoice_id: i64) -> laravel::Result<InvoiceForNfse> {
    db::query!(
        "SELECT i.id, i.client_contact_id, i.status, i.invoice_number,
                i.competence_month::text AS competence_month,
                i.service_description, i.public_body_payer, i.gross_cents, i.expense_cents,
                i.irrf_cents, i.irrf_calculated, i.csll_cents, i.csrf_cents, i.iss_cents, i.iss_rate_bps, i.contributions_calculated,
                i.typed_withheld_cents,
                (i.nsfe_number IS NOT NULL OR i.nsfe_issued_on IS NOT NULL OR i.nsfe_xml_encrypted IS NOT NULL) AS has_recorded_nsfe,
                c.name AS client_name, c.email AS client_email,
                f.name AS firm_name, f.legal_form AS firm_legal_form, f.tax_regime AS firm_tax_regime,
                f.iss_fixo AS firm_iss_fixo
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
        "SELECT document_kind, document_encrypted, address_encrypted, personal_use, public_body_level
         FROM finance_contact_documents
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .select_one_as::<ClientRow>()
    .await?;
    Ok(row.map(|row| taker_from_row(row, name, email)))
}

pub(super) fn taker_from_row(row: ClientRow, name: &str, email: Option<&str>) -> TakerData {
    let (kind, document, address, personal_use, level) = row;
    let details = ClientDetails::from_columns(address, personal_use, level);
    TakerData {
        document_kind: kind,
        document_digits: document.as_str().to_owned(),
        name: name.to_owned(),
        email: email.map(str::to_owned),
        address: details.address,
        personal_use: details.personal_use,
        public_body_level: details.public_body_level,
    }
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
    check: &EmissionCheck<'_>,
    route: &ProviderRoute,
    cert: Option<&FirmCertificateSummary>,
    doc: Option<&NfseDocumentSummary>,
) -> Vec<String> {
    let settings = check.settings;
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
    check_required_firm_fields(settings, &mut issues);
    collect_tax_consistency_issues(inv, check, &mut issues);
    collect_competence_issues(inv, &mut issues);
    check_cert_taker_and_doc(cert, check.taker, doc, &mut issues);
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
            "Já existe uma NFS-e com situação '{}' neste ambiente para esta fatura.",
            nfse_status_label_pt_br(&existing.status)
        ));
    }
}

fn check_required_firm_fields(settings: &FirmNfseSettings, issues: &mut Vec<String>) {
    if settings.cnpj.as_deref().is_none_or(str::is_empty) {
        issues.push("Informe o CNPJ do escritório nas configurações de NFS-e.".to_owned());
    }
    if settings.dps_series.as_deref().is_none_or(str::is_empty) {
        issues.push("Informe a série da DPS/RPS nas configurações de NFS-e.".to_owned());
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

/// Deterministic HMAC-SHA256 hex digest keyed with `APP_KEY` binding the previewed taker name
/// CPF/CNPJ, address and other client answers to confirmation so the digest cannot be forged or probed offline (H5, F5).
pub(crate) fn compute_taker_digest(taker_name: &str, taker: Option<&TakerData>) -> laravel::Result<String> {
    let encrypter = crypt::Encrypter::from_config(&laravel::config().app)?;
    let mut mac = <HmacSha256 as KeyInit>::new_from_slice(encrypter.key()).map_err(|_| laravel::abort(500))?;
    mac.update(TAKER_DIGEST_DOMAIN);
    mac.update(b"\0");
    mac.update(taker_name.trim().as_bytes());
    mac.update(b"\0");
    if let Some(t) = taker {
        mac.update(t.document_kind.trim().as_bytes());
        mac.update(b"\0");
        mac.update(t.document_digits.trim().as_bytes());
        mac.update(b"\0");
        mac.update(serde_json::to_string(&(&t.address, t.personal_use, &t.public_body_level))?.as_bytes());
    }
    Ok(hex::encode(mac.finalize().into_bytes()))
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
