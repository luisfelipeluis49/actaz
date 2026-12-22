//! Provider-agnostic, atomic, human-only NFS-e issuance, timeout reconciliation, and cancellation (#439, ADR 0086).

use crate::models::User;
use crate::models::deadline_workflow::invalid;

use super::custody::{
    ACTION_NFSE_CANCEL, ACTION_NFSE_ISSUE, ACTION_NFSE_QUERY, append_usage_log, load_active_firm_certificate,
};
use super::errors::explain_rejection;
use super::issuance_store::{
    claim_emission_slot, finalize_authorized, finalize_rejected, finalize_validated_only, load_uncertain_doc,
    mark_cancelled, mark_uncertain, store_signed_dps_and_mark_sending, touch_last_checked,
};
use super::preview::{
    InvoiceForNfse, NfseDocumentSummary, latest_doc_for_invoice, load_emitted_invoice, load_taker_data,
    preview_for_invoice, resolved_service_description,
};
use super::provider::{
    CancelNfseOutcome, CancelNfseRequest, EmitDpsOutcome, EmitDpsRequest, NfseEmissionPayload, NfseEnvironment,
    NfseProvider, NfseTransportError, QueryDpsOutcome, QueryDpsRequest,
};
use super::settings::{FirmNfseSettings, get_settings};

/// Human-confirmed emission of an NFS-e for an emitted invoice via the resolved provider.
pub async fn issue_for_invoice(
    firm_id: i64,
    invoice_id: i64,
    actor: &User,
    provider: &dyn NfseProvider,
) -> laravel::Result<NfseDocumentSummary> {
    ensure_preview_can_issue(firm_id, invoice_id).await?;
    let inv = load_emitted_invoice(firm_id, invoice_id).await?;
    let settings = get_settings(firm_id).await?;
    let taker = load_taker_data(
        firm_id,
        inv.client_contact_id,
        &inv.client_name,
        inv.client_email.as_deref(),
    )
    .await?;
    let (cert_id, cert_cnpj, loaded_cert) = load_active_firm_certificate(firm_id).await?;
    ensure_cert_matches_settings(&settings, &cert_cnpj)?;

    let claimed = claim_emission_slot(firm_id, invoice_id, actor.id, &inv, &settings, taker, provider).await?;
    transmit_claimed_dps(firm_id, invoice_id, actor.id, cert_id, &loaded_cert, &claimed, provider).await?;
    latest_doc_for_invoice(firm_id, invoice_id)
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn transmit_claimed_dps(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    cert_id: i64,
    loaded_cert: &crate::services::certificates::LoadedA1Certificate,
    claimed: &super::issuance_store::ClaimedSlot,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let signed_xml = provider
        .build_and_sign_emission(&claimed.payload, &claimed.dps_id, loaded_cert)
        .map_err(|_| laravel::abort(500))?;
    store_signed_dps_and_mark_sending(firm_id, claimed.doc_id, &signed_xml).await?;
    let send_res = provider
        .emit_dps(EmitDpsRequest {
            environment: claimed.payload.environment,
            dps_id: &claimed.dps_id,
            signed_xml: &signed_xml,
            cert: loaded_cert,
        })
        .await;
    let outcome = if send_res.is_ok() { "ok" } else { "error" };
    append_usage_log(
        firm_id,
        Some(cert_id),
        Some(actor_id),
        Some(claimed.doc_id),
        ACTION_NFSE_ISSUE,
        outcome,
    )
    .await?;
    apply_emit_outcome(firm_id, invoice_id, claimed.doc_id, actor_id, send_res).await
}

async fn ensure_preview_can_issue(firm_id: i64, invoice_id: i64) -> laravel::Result<()> {
    let preview = preview_for_invoice(firm_id, invoice_id).await?;
    if !preview.can_issue {
        let msg = preview
            .blocking_issues
            .first()
            .cloned()
            .unwrap_or_else(|| "Não é possível emitir a NFS-e para esta fatura.".to_owned());
        return Err(invalid("nfse", &msg));
    }
    Ok(())
}

async fn apply_emit_outcome(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    actor_id: i64,
    res: Result<EmitDpsOutcome, NfseTransportError>,
) -> laravel::Result<()> {
    match res {
        Ok(EmitDpsOutcome::Authorized(note)) => finalize_authorized(firm_id, invoice_id, doc_id, actor_id, &note).await,
        Ok(EmitDpsOutcome::ValidatedOnly { summary, raw_xml }) => {
            finalize_validated_only(firm_id, doc_id, actor_id, &summary, &raw_xml).await
        }
        Ok(EmitDpsOutcome::Rejected { code, message }) => {
            finalize_rejected(firm_id, doc_id, actor_id, &code, &message).await
        }
        Err(_) => mark_uncertain(firm_id, doc_id, actor_id).await,
    }
}

/// Resolves an `incerta` NFS-e by querying the provider with its deterministic identifier. Never re-issues.
pub async fn reconcile_uncertain(
    firm_id: i64,
    invoice_id: i64,
    actor: &User,
    provider: &dyn NfseProvider,
) -> laravel::Result<NfseDocumentSummary> {
    let doc = load_uncertain_doc(firm_id, invoice_id).await?;
    let settings = get_settings(firm_id).await?;
    let (cert_id, cert_cnpj, loaded_cert) = load_active_firm_certificate(firm_id).await?;
    let res = provider
        .query_by_dps_id(QueryDpsRequest {
            environment: NfseEnvironment::from_db(&doc.environment),
            dps_id: &doc.dps_id,
            issuer_cnpj: &cert_cnpj,
            issuer_im: settings.municipal_registration.as_deref(),
            document_series: &doc.dps_series,
            document_number: doc.dps_number,
            cert: &loaded_cert,
        })
        .await;
    let outcome = if res.is_ok() { "ok" } else { "error" };
    append_usage_log(
        firm_id,
        Some(cert_id),
        Some(actor.id),
        Some(doc.id),
        ACTION_NFSE_QUERY,
        outcome,
    )
    .await?;
    apply_query_outcome(firm_id, invoice_id, doc.id, actor.id, res).await?;
    latest_doc_for_invoice(firm_id, invoice_id)
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn apply_query_outcome(
    firm_id: i64,
    invoice_id: i64,
    doc_id: i64,
    actor_id: i64,
    res: Result<QueryDpsOutcome, NfseTransportError>,
) -> laravel::Result<()> {
    match res {
        Ok(QueryDpsOutcome::Found(note)) => finalize_authorized(firm_id, invoice_id, doc_id, actor_id, &note).await,
        Ok(QueryDpsOutcome::NotFound) => {
            finalize_rejected(
                firm_id,
                doc_id,
                actor_id,
                "NAO_LOCALIZADA",
                "A autoridade fiscal confirmou que este envio não gerou nota autorizada. Você pode tentar emitir novamente.",
            )
            .await
        }
        Err(_) => touch_last_checked(firm_id, doc_id).await,
    }
}

/// Cancels an authorized NFS-e at the tax authority before invoice cancellation.
pub async fn cancel_authorized(
    firm_id: i64,
    invoice_id: i64,
    reason_code: &str,
    reason_text: &str,
    actor: &User,
    provider: &dyn NfseProvider,
) -> laravel::Result<NfseDocumentSummary> {
    validate_cancel_reason(reason_code, reason_text)?;
    let doc = load_cancellable_doc(firm_id, invoice_id).await?;
    let settings = get_settings(firm_id).await?;
    let (cert_id, cert_cnpj, loaded_cert) = load_active_firm_certificate(firm_id).await?;
    let res = send_cancel_request(
        &doc,
        &settings,
        &cert_cnpj,
        &loaded_cert,
        reason_code,
        reason_text,
        provider,
    )
    .await?;
    let outcome = if res.is_ok() { "ok" } else { "error" };
    append_usage_log(
        firm_id,
        Some(cert_id),
        Some(actor.id),
        Some(doc.id),
        ACTION_NFSE_CANCEL,
        outcome,
    )
    .await?;
    apply_cancel_outcome(firm_id, doc.id, actor.id, reason_code.trim(), reason_text.trim(), res).await?;
    latest_doc_for_invoice(firm_id, invoice_id)
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn send_cancel_request(
    doc: &NfseDocumentSummary,
    settings: &FirmNfseSettings,
    cert_cnpj: &str,
    loaded_cert: &crate::services::certificates::LoadedA1Certificate,
    reason_code: &str,
    reason_text: &str,
    provider: &dyn NfseProvider,
) -> laravel::Result<Result<CancelNfseOutcome, NfseTransportError>> {
    let nfse_number = doc.nfse_number.as_deref().ok_or_else(|| laravel::abort(500))?;
    let event_at_iso = current_sao_paulo_iso()?;
    Ok(provider
        .cancel_nfse(CancelNfseRequest {
            environment: NfseEnvironment::from_db(&doc.environment),
            access_key: doc.access_key.as_deref(),
            nfse_number,
            issuer_cnpj: cert_cnpj,
            issuer_im: settings.municipal_registration.as_deref(),
            reason_code: reason_code.trim(),
            reason_text: reason_text.trim(),
            event_at_iso: &event_at_iso,
            cert: loaded_cert,
        })
        .await)
}

async fn load_cancellable_doc(firm_id: i64, invoice_id: i64) -> laravel::Result<NfseDocumentSummary> {
    let doc = latest_doc_for_invoice(firm_id, invoice_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if doc.status != "autorizada" {
        return Err(invalid(
            "reason_text",
            "Apenas uma NFS-e autorizada pode ser cancelada na autoridade fiscal.",
        ));
    }
    Ok(doc)
}

async fn apply_cancel_outcome(
    firm_id: i64,
    doc_id: i64,
    actor_id: i64,
    reason_code: &str,
    reason_text: &str,
    res: Result<CancelNfseOutcome, NfseTransportError>,
) -> laravel::Result<()> {
    match res {
        Ok(CancelNfseOutcome::Cancelled { event_xml }) => {
            mark_cancelled(firm_id, doc_id, actor_id, reason_code, reason_text, &event_xml).await
        }
        Ok(CancelNfseOutcome::Rejected { code, message }) => {
            let plain = explain_rejection(&code, &message);
            let msg = format!("{} ({}) — {}", plain.message, plain.code, plain.guidance);
            Err(invalid("reason_text", &msg))
        }
        Err(_) => Err(invalid(
            "reason_text",
            "Tempo esgotado ao comunicar o cancelamento à autoridade fiscal. Verifique no portal antes de repetir.",
        )),
    }
}

fn ensure_cert_matches_settings(settings: &FirmNfseSettings, cert_cnpj: &str) -> laravel::Result<()> {
    if settings.cnpj.as_deref() != Some(cert_cnpj) {
        return Err(invalid(
            "certificate",
            "O CNPJ do certificado e-CNPJ A1 ativo não corresponde ao CNPJ configurado para o escritório.",
        ));
    }
    Ok(())
}

pub(super) fn build_emission_payload(
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
    series: &str,
    number: i64,
    env: &str,
    taker: Option<super::xml::TakerData>,
) -> laravel::Result<NfseEmissionPayload> {
    let op_simp = settings.op_simp_nac.clone().ok_or_else(|| {
        invalid(
            "op_simp_nac",
            "Configure o enquadramento tributário nas definições de NFS-e.",
        )
    })?;
    let reg_esp = effective_reg_esp_trib(inv.firm_iss_fixo, &op_simp, &settings.reg_esp_trib);
    Ok(NfseEmissionPayload {
        environment: NfseEnvironment::from_db(env),
        issued_at_iso: current_sao_paulo_iso()?,
        competence_date: inv.competence_month[..10].to_owned(),
        document_series: series.to_owned(),
        document_number: number,
        municipality_ibge: settings.municipality_ibge.clone().unwrap_or_default(),
        issuer_cnpj: settings.cnpj.clone().unwrap_or_default(),
        municipal_registration: settings.municipal_registration.clone(),
        op_simp_nac: op_simp,
        reg_ap_trib_sn: settings.reg_ap_trib_sn.clone(),
        reg_esp_trib: reg_esp,
        taker,
        national_service_code: settings.national_service_code.clone(),
        municipal_service_code: settings.municipal_service_code.clone(),
        nbs_code: settings.nbs_code.clone(),
        service_description: resolved_service_description(inv),
        service_gross_cents: inv.gross_cents,
        iss_retained: inv.iss_cents > 0 && !inv.firm_iss_fixo,
        iss_rate_bps: settings.iss_rate_bps.unwrap_or(0),
        irrf_cents: inv.irrf_cents,
        csrf_cents: inv.csrf_cents,
    })
}

fn effective_reg_esp_trib(firm_iss_fixo: bool, op_simp_nac: &str, configured: &str) -> String {
    if firm_iss_fixo && op_simp_nac == "1" {
        "6".to_owned()
    } else {
        configured.to_owned()
    }
}

fn validate_cancel_reason(reason_code: &str, reason_text: &str) -> laravel::Result<()> {
    if !matches!(reason_code.trim(), "1" | "2" | "9") {
        return Err(invalid(
            "reason_code",
            "Selecione o motivo oficial do cancelamento (1 - Erro na emissão, 2 - Serviço não prestado ou 9 - Outros).",
        ));
    }
    let len = reason_text.trim().chars().count();
    if !(15..=255).contains(&len) {
        return Err(invalid(
            "reason_text",
            "A justificativa do cancelamento deve ter entre 15 e 255 caracteres.",
        ));
    }
    Ok(())
}

fn current_sao_paulo_iso() -> laravel::Result<String> {
    let sp = laravel::now().in_tz("America/Sao_Paulo")?;
    let (date, time) = (sp.date(), sp.time());
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}-03:00",
        date.year(),
        date.month(),
        date.day(),
        time.hour(),
        time.minute(),
        time.second()
    ))
}
