//! Provider-agnostic, atomic, human-only NFS-e emission orchestration (#439, ADR 0086).

use crate::models::User;
use crate::models::deadline_workflow::invalid;

use super::client_details::load_taker_data;
use super::contract::{EmissionCheck, ExpectedNoteIdentity, NoteDoubt};
use super::custody::{ACTION_NFSE_ISSUE, append_usage_log, load_active_firm_certificate};
use super::issuance_close::AttemptRef;
use super::issuance_finalize::{finalize_rejected, finalize_validated_only, store_refused_resend};
use super::issuance_found::{Finding, FoundNote, store_found_note};
use super::issuance_queries::store_signed_dps_and_mark_sending;
use super::issuance_store::{ClaimInput, ClaimedSlot, claim_emission_slot};
use super::issuance_unsettled::{mark_not_sent, mark_uncertain};
use super::national_fields::{GovernmentPurchase, NationalFields, national_fields};
use super::preview::{
    InvoiceForNfse, NfseDocumentSummary, emission_check, load_doc_summary_by_id, load_emitted_invoice,
    preview_for_invoice, resolved_service_description,
};
use super::provider::{
    AuthorizedNote, EmitDpsOutcome, EmitDpsRequest, NfseEmissionPayload, NfseEnvironment, NfseProvider,
    NfseTransportError,
};
use super::settings::{FirmNfseSettings, get_settings};
use super::state_notes::validated_texts;
use super::tax_start::tax_start;

/// Snapshot echoed by the human confirmation form to prove it matches the preview shown (H5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewConfirmation {
    pub environment: String,
    pub settings_revision: i64,
    pub service_gross_cents: i64,
    pub iss_cents: i64,
    pub irrf_cents: i64,
    pub csll_cents: i64,
    pub csrf_cents: i64,
    pub taker_digest: String,
    /// Answer to `ClientQuestions::purchase`, when the preview asked for it.
    pub purchase: Option<GovernmentPurchase>,
}

/// Human-confirmed emission of an NFS-e for an emitted invoice via the resolved provider.
pub async fn issue_for_invoice(
    firm_id: i64,
    invoice_id: i64,
    actor: &User,
    confirmation: &PreviewConfirmation,
    provider: &dyn NfseProvider,
) -> laravel::Result<NfseDocumentSummary> {
    let (inv, settings, taker, cert_id, cert_cnpj, loaded_cert) = load_emission_context(firm_id, invoice_id).await?;
    let claimed = claim_emission_slot(ClaimInput {
        firm_id,
        invoice_id,
        actor_id: actor.id,
        cert_id,
        cert_cnpj: &cert_cnpj,
        inv: &inv,
        settings: &settings,
        taker,
        confirm: confirmation,
        provider,
        start: tax_start().await?,
    })
    .await?;
    transmit_claimed_dps(firm_id, invoice_id, actor.id, cert_id, &loaded_cert, &claimed, provider).await?;
    load_doc_summary_by_id(firm_id, claimed.doc_id)
        .await?
        .ok_or_else(|| laravel::abort(500))
}

#[allow(clippy::type_complexity)]
async fn load_emission_context(
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<(
    InvoiceForNfse,
    FirmNfseSettings,
    Option<super::xml::TakerData>,
    i64,
    String,
    crate::services::certificates::LoadedA1Certificate,
)> {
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
    Ok((inv, settings, taker, cert_id, cert_cnpj, loaded_cert))
}

async fn prepare_signed_xml_for_send(
    firm_id: i64,
    loaded_cert: &crate::services::certificates::LoadedA1Certificate,
    claimed: &ClaimedSlot,
    provider: &dyn NfseProvider,
) -> laravel::Result<(String, i64)> {
    if let Some(stored) = &claimed.preexisting_signed_xml {
        return Ok((stored.clone(), claimed.revision));
    }
    let built = provider
        .build_and_sign_emission(&claimed.payload, &claimed.dps_id, loaded_cert)
        .map_err(|err| invalid("nfse", &format!("Falha ao montar/assinar o XML da NFS-e: {err}")))?;
    let author = provider.split_author();
    let announced = claimed
        .payload
        .national
        .split
        .map(|split| author.note_total_cents(&split));
    let rev = store_signed_dps_and_mark_sending(firm_id, claimed.doc_id, claimed.revision, (&built, announced)).await?;
    Ok((built, rev))
}

async fn transmit_claimed_dps(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    cert_id: i64,
    loaded_cert: &crate::services::certificates::LoadedA1Certificate,
    claimed: &ClaimedSlot,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let (signed_xml, sending_rev) = prepare_signed_xml_for_send(firm_id, loaded_cert, claimed, provider).await?;
    let send_res = provider
        .emit_dps(EmitDpsRequest {
            environment: claimed.payload.environment,
            dps_id: &claimed.dps_id,
            signed_xml: &signed_xml,
            cert: loaded_cert,
        })
        .await;
    let outcome = if send_res.is_ok() { "ok" } else { "error" };
    // B5: persist provider outcome BEFORE usage log so an authorized note can never be lost.
    let sent = SentRequest {
        claimed,
        sending_rev,
        signed_xml: &signed_xml,
        provider,
    };
    let save_res = apply_emit_outcome(firm_id, invoice_id, actor_id, &sent, send_res).await;
    best_effort_usage_log(
        firm_id,
        Some(cert_id),
        Some(actor_id),
        Some(claimed.doc_id),
        ACTION_NFSE_ISSUE,
        outcome,
    )
    .await;
    save_res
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
    if preview.route.provider().is_none() {
        return Err(invalid(
            "nfse",
            "Nenhum provedor de NFS-e resolvido para este escritório.",
        ));
    }
    Ok(())
}

/// One transmitted request: its claimed document, the revision it was sent at, and its exact XML.
struct SentRequest<'a> {
    claimed: &'a ClaimedSlot,
    sending_rev: i64,
    signed_xml: &'a str,
    provider: &'a dyn NfseProvider,
}

async fn apply_emit_outcome(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    sent: &SentRequest<'_>,
    res: Result<EmitDpsOutcome, NfseTransportError>,
) -> laravel::Result<()> {
    let (claimed, rev, provider) = (sent.claimed, sent.sending_rev, sent.provider);
    let doc_id = claimed.doc_id;
    let attempt = AttemptRef {
        firm_id,
        invoice_id,
        document_id: doc_id,
    };
    match res {
        Ok(EmitDpsOutcome::Authorized(note)) => {
            let expected = expected_from_claimed(claimed, sent.signed_xml);
            store_returned_note(attempt, actor_id, &expected, &note, provider).await
        }
        Ok(EmitDpsOutcome::ValidatedOnly {
            summary,
            raw_xml,
            names_a_note,
        }) => {
            let texts = validated_texts(names_a_note);
            finalize_validated_only(firm_id, doc_id, rev, actor_id, &summary, texts, &raw_xml).await
        }
        Ok(EmitDpsOutcome::Rejected { code, message }) => apply_refusal(attempt, actor_id, sent, &code, &message).await,
        Err(NfseTransportError::NotSent(cause)) => {
            mark_not_sent(firm_id, doc_id, rev, actor_id, &cause, claimed.nothing_sent_before).await
        }
        Err(error) => match error.seen_note() {
            Some((number, message)) => store_sighting(attempt, actor_id, number, message, provider).await,
            None => mark_uncertain(firm_id, doc_id, rev, actor_id, error.unclear_reply()).await,
        },
    }
}

/// A refusal that means "this document already exists" shows a note, which may be our own. Any other one
/// settles the attempt only when no earlier request of it had left.
async fn apply_refusal(
    attempt: AttemptRef,
    actor_id: i64,
    sent: &SentRequest<'_>,
    code: &str,
    message: &str,
) -> laravel::Result<()> {
    let (claimed, rev, provider) = (sent.claimed, sent.sending_rev, sent.provider);
    if provider.is_duplicate_rejection_code(code) {
        let text = provider.texts().duplicate_document;
        return store_sighting(attempt, actor_id, None, text, provider).await;
    }
    let plain = provider.explain_rejection(code, message);
    if claimed.nothing_sent_before {
        finalize_rejected(attempt.firm_id, claimed.doc_id, rev, actor_id, &plain).await
    } else {
        store_refused_resend(attempt.firm_id, claimed.doc_id, rev, actor_id, &plain).await
    }
}

fn expected_from_claimed<'a>(claimed: &'a ClaimedSlot, signed_xml: &'a str) -> ExpectedNoteIdentity<'a> {
    ExpectedNoteIdentity {
        dps_id: &claimed.dps_id,
        issuer_cnpj: &claimed.issuer_cnpj,
        taker_document_digits: claimed.taker_document_digits.as_deref(),
        service_gross_cents: claimed.service_gross_cents,
        signed_request_xml: Some(signed_xml),
    }
}

/// A note the authority returned becomes ours only when it matches what was asked for.
pub(super) async fn store_returned_note(
    attempt: AttemptRef,
    actor_id: i64,
    expected: &ExpectedNoteIdentity<'_>,
    note: &AuthorizedNote,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let verified = provider.verify_authorized_note(note, expected);
    let finding = match &verified {
        Ok(()) => Finding::Ours(note),
        Err(NoteDoubt::NotOurs(detail)) => Finding::Foreign { note, detail },
        Err(NoteDoubt::Unclear(message)) => Finding::Seen {
            number: note.nfse_number.as_deref(),
            message,
        },
    };
    let found = FoundNote {
        attempt,
        actor_id,
        finding,
        provider,
    };
    store_found_note(&found).await.map(|_| ())
}

/// The authority has a note that ActaZ could not read, choose or fetch.
pub(super) async fn store_sighting(
    attempt: AttemptRef,
    actor_id: i64,
    number: Option<&str>,
    message: &str,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let found = FoundNote {
        attempt,
        actor_id,
        finding: Finding::Seen { number, message },
        provider,
    };
    store_found_note(&found).await.map(|_| ())
}

pub(super) async fn best_effort_usage_log(
    firm_id: i64,
    cert_id: Option<i64>,
    user_id: Option<i64>,
    doc_id: Option<i64>,
    action: &str,
    outcome: &str,
) {
    if let Err(err) = append_usage_log(firm_id, cert_id, user_id, doc_id, action, outcome).await {
        tracing::warn!(
            firm_id,
            doc_id,
            action,
            "failed to append firm_certificate_usage_logs: {err}"
        );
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

fn resolve_regime_and_ibscbs(
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
) -> laravel::Result<(String, String, Option<super::xml::IbsCbsClassification>)> {
    let op_simp = settings.op_simp_nac.clone().ok_or_else(|| {
        invalid(
            "op_simp_nac",
            "Configure o enquadramento tributário nas definições de NFS-e.",
        )
    })?;
    let reg_esp = if inv.firm_iss_fixo && op_simp == "1" {
        "6".to_owned()
    } else {
        settings.reg_esp_trib.clone()
    };
    let ibscbs = (op_simp == "1").then(|| settings.ibscbs_classification()).flatten();
    Ok((op_simp, reg_esp, ibscbs))
}

pub(super) fn build_emission_payload(
    req: &ClaimInput<'_>,
    series: &str,
    number: i64,
    env: &str,
) -> laravel::Result<NfseEmissionPayload> {
    let (inv, settings) = (req.inv, req.settings);
    let (op_simp_nac, reg_esp_trib, ibscbs) = resolve_regime_and_ibscbs(inv, settings)?;
    let (municipality_ibge, issuer_cnpj, competence_date) = resolve_required_payload_fields(inv, settings)?;
    let iss_retained = inv.iss_cents > 0 && !inv.firm_iss_fixo;
    let (service_description, issued_at_iso) = (resolved_service_description(inv), current_sao_paulo_iso());
    let national = payload_national_fields(req, &service_description, &issued_at_iso);
    Ok(NfseEmissionPayload {
        environment: NfseEnvironment::from_db(env),
        issued_at_iso,
        competence_date,
        document_series: series.to_owned(),
        document_number: number,
        municipality_ibge,
        issuer_cnpj,
        municipal_registration: settings.municipal_registration.clone(),
        op_simp_nac,
        reg_esp_trib,
        taker: req.taker.clone(),
        national_service_code: settings.national_service_code.clone(),
        municipal_service_code: settings.municipal_service_code.clone(),
        nbs_code: settings.nbs_code.clone(),
        ibscbs,
        public_body_payer: inv.public_body_payer,
        service_description,
        service_gross_cents: inv.gross_cents,
        iss_retained,
        iss_rate_bps: resolve_payload_iss_rate(settings.iss_rate_bps, iss_retained)?,
        irrf_cents: inv.irrf_cents,
        csll_cents: inv.csll_cents,
        csrf_cents: inv.csrf_cents,
        municipal_tax: settings.municipal_tax(),
        national,
    })
}

fn payload_national_fields(req: &ClaimInput<'_>, description: &str, issued_at_iso: &str) -> NationalFields {
    let dates = (issued_at_iso, req.start);
    national_fields(&EmissionCheck {
        purchase: req.confirm.purchase.as_ref(),
        ..emission_check(req.inv, req.settings, req.taker.as_ref(), description, dates)
    })
}

fn resolve_required_payload_fields(
    inv: &InvoiceForNfse,
    settings: &FirmNfseSettings,
) -> laravel::Result<(String, String, String)> {
    let ibge = required_setting_digits(
        settings.municipality_ibge.as_deref(),
        7,
        "municipality_ibge",
        "Informe o código IBGE do município (7 dígitos) nas configurações de NFS-e.",
    )?;
    let cnpj = required_setting_digits(
        settings.cnpj.as_deref(),
        14,
        "cnpj",
        "Informe o CNPJ do escritório nas configurações de NFS-e.",
    )?;
    let comp = inv
        .competence_month
        .get(..10)
        .ok_or_else(|| invalid("nfse", "A data de competência da fatura é inválida."))?
        .to_owned();
    Ok((ibge, cnpj, comp))
}

fn required_setting_digits(raw: Option<&str>, expected_len: usize, field: &str, msg: &str) -> laravel::Result<String> {
    let Some(val) = raw.map(str::trim).filter(|v| v.len() == expected_len) else {
        return Err(invalid(field, msg));
    };
    Ok(val.to_owned())
}

fn resolve_payload_iss_rate(configured: Option<i32>, iss_retained: bool) -> laravel::Result<Option<i32>> {
    if iss_retained && configured.is_none_or(|r| r <= 0) {
        return Err(invalid(
            "iss_rate_bps",
            "Informe a alíquota de ISS na \"Configuração de ISS\" do faturamento quando houver ISS retido.",
        ));
    }
    Ok(configured)
}

/// Converts a UTC `Timestamp` to `(year, month, day, hour, minute, second)` in fixed Brasília
/// time (`UTC-03:00`, permanently fixed since Decreto nº 9.772/2019 abolished DST), infallibly.
pub(super) fn brt_datetime_parts(ts: laravel::time::Timestamp) -> (i32, u8, u8, u8, u8, u8) {
    let secs = ts.as_second() - 3 * 3600;
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
    if m <= 2 {
        y += 1;
    }
    (
        y as i32,
        m,
        d,
        (sod / 3600) as u8,
        ((sod % 3600) / 60) as u8,
        (sod % 60) as u8,
    )
}

pub(super) fn current_sao_paulo_iso() -> String {
    let (y, m, d, hh, mm, ss) = brt_datetime_parts(laravel::now().timestamp());
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}-03:00")
}
