//! Atomic claim, stale in-flight recovery (B5), preview confirmation binding (H5),
//! and stored-XML same-ID resend (H3, H4) for `nfse_documents` (#439, ADR 0086).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use subtle::ConstantTimeEq;

use crate::models::deadline_workflow::invalid;

use super::client_details::{client_row_tx, taker_from_row};
use super::contract::EmissionCheck;
use super::issuance::{PreviewConfirmation, build_emission_payload, current_sao_paulo_iso};
use super::issuance_history::refuse_second_note_tx;
use super::issuance_locks::share_firm_tx;
use super::issuance_queries::{STALE_INFLIGHT_SECS, promote_stale_sending_tx};
use super::preview::{
    InvoiceForNfse, compute_taker_digest, emission_check, nfse_status_label_pt_br, resolved_service_description,
};
use super::provider::{NfseEmissionPayload, NfseProvider};
use super::settings::FirmNfseSettings;
use super::tax_checks::{collect_competence_issues, collect_tax_consistency_issues};
use super::tax_start::TaxStart;

#[derive(db::FromRow)]
struct ActiveDocRow {
    id: i64,
    provider: String,
    environment: String,
    status: String,
    dps_series: String,
    dps_number: i64,
    dps_id: String,
    issuer_cnpj: String,
    taker_document_encrypted: Option<Encrypted<String>>,
    service_gross_cents: i64,
    dps_xml_encrypted: Option<Encrypted<String>>,
    nothing_sent: bool,
    revision: i64,
    is_stale: bool,
}

pub(super) struct ClaimInput<'a> {
    pub firm_id: i64,
    pub invoice_id: i64,
    pub actor_id: i64,
    pub cert_id: i64,
    pub cert_cnpj: &'a str,
    pub inv: &'a InvoiceForNfse,
    pub settings: &'a FirmNfseSettings,
    pub taker: Option<super::xml::TakerData>,
    pub confirm: &'a PreviewConfirmation,
    pub provider: &'a dyn NfseProvider,
    pub start: TaxStart,
}

pub(super) struct ClaimedSlot {
    pub doc_id: i64,
    pub dps_id: String,
    pub issuer_cnpj: String,
    pub taker_document_digits: Option<String>,
    pub service_gross_cents: i64,
    pub revision: i64,
    pub payload: NfseEmissionPayload,
    /// No request of this document had left before this attempt to send it.
    pub nothing_sent_before: bool,
    /// When resending after `nao_localizada`, holds the exact previously signed XML (H4).
    pub preexisting_signed_xml: Option<String>,
}

pub(super) async fn claim_emission_slot(req: ClaimInput<'_>) -> laravel::Result<ClaimedSlot> {
    db::transaction(async |tx| claim_in_tx(tx, &req).await).await
}

async fn claim_in_tx(tx: &mut Transaction<'_>, req: &ClaimInput<'_>) -> laravel::Result<ClaimedSlot> {
    share_firm_tx(tx, req.firm_id).await?;
    verify_invoice_and_preview_tx(tx, req.firm_id, req.invoice_id, req.confirm, &req.settings.environment).await?;
    let locked = lock_and_verify_settings_tx(tx, req.firm_id, req.confirm).await?;
    refuse_second_note_tx(tx, req.firm_id, req.invoice_id, &locked.env).await?;
    let active = lock_active_doc_for_env_tx(tx, req.firm_id, req.invoice_id, &locked.env).await?;
    let resends_stored = active.as_ref().is_some_and(|doc| doc.status == "nao_localizada");
    check_tax_rules_before_claim(req, resends_stored)?;
    match active {
        Some(doc) => resume_or_resend_active_tx(tx, req, doc).await,
        None => allocate_new_doc_tx(tx, req, &locked).await,
    }
}

fn check_tax_rules_before_claim(req: &ClaimInput<'_>, resends_stored: bool) -> laravel::Result<()> {
    let mut issues = Vec::new();
    let (description, now) = (resolved_service_description(req.inv), current_sao_paulo_iso());
    let check = EmissionCheck {
        resends_stored_request: resends_stored,
        purchase: req.confirm.purchase.as_ref(),
        ..emission_check(
            req.inv,
            req.settings,
            req.taker.as_ref(),
            &description,
            (&now, req.start),
        )
    };
    collect_tax_consistency_issues(req.inv, &check, &mut issues);
    collect_competence_issues(req.inv, &mut issues);
    issues.extend(req.provider.emission_issues(&check));
    if let Some(first) = issues.first() {
        return Err(invalid("nfse", first));
    }
    if !resends_stored && req.provider.client_questions(&check).purchase && check.purchase.is_none() {
        return Err(invalid(
            "purchase_kind",
            "O cliente é um órgão público. Informe como o pagamento e o serviço se relacionam (regra E0903).",
        ));
    }
    Ok(())
}

fn ensure_preview_amounts_match(
    actual: (i64, i64, i64, i64, i64),
    confirm: &PreviewConfirmation,
) -> laravel::Result<()> {
    let expected = (
        confirm.service_gross_cents,
        confirm.iss_cents,
        confirm.irrf_cents,
        confirm.csll_cents,
        confirm.csrf_cents,
    );
    if actual != expected {
        return Err(invalid(
            "preview",
            "Os valores fiscais da fatura mudaram após a prévia. Revise a nova prévia antes de confirmar.",
        ));
    }
    Ok(())
}

async fn verify_invoice_and_preview_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    confirm: &PreviewConfirmation,
    target_env: &str,
) -> laravel::Result<()> {
    let row = tx
        .query(
            "SELECT status, client_contact_id, gross_cents, iss_cents, irrf_cents, csll_cents, csrf_cents,
                    (nsfe_number IS NOT NULL OR nsfe_issued_on IS NOT NULL OR nsfe_xml_encrypted IS NOT NULL)
             FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(firm_id)
        .bind(invoice_id)
        .select_one_as::<(String, i64, i64, i64, i64, i64, i64, bool)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if row.0 != "emitida" {
        return Err(invalid("nfse", "Apenas faturas emitidas podem gerar NFS-e."));
    }
    ensure_preview_amounts_match((row.2, row.3, row.4, row.5, row.6), confirm)?;
    ensure_preview_taker_matches_tx(tx, firm_id, row.1, confirm).await?;
    if target_env == "producao" && row.7 {
        return Err(invalid(
            "nfse",
            "Esta fatura já possui uma NFS-e registrada. Cancele primeiro a nota anterior ou utilize o registro existente.",
        ));
    }
    Ok(())
}

async fn ensure_preview_taker_matches_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    confirm: &PreviewConfirmation,
) -> laravel::Result<()> {
    let name = tx
        .query("SELECT name FROM contacts WHERE firm_id = $1 AND id = $2")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let taker = client_row_tx(tx, firm_id, contact_id)
        .await?
        .and_then(|row| taker_from_row(row, &name, None));
    let expected_digest = compute_taker_digest(&name, taker.as_ref())?;
    let matches: bool = expected_digest.as_bytes().ct_eq(confirm.taker_digest.as_bytes()).into();
    if !matches {
        return Err(invalid(
            "preview",
            "Os dados do tomador (nome, CPF/CNPJ ou endereço) mudaram após a prévia. Revise a nova prévia antes de confirmar.",
        ));
    }
    Ok(())
}

struct LockedSettingsRow {
    series: String,
    next_num: i64,
    env: String,
}

async fn lock_and_verify_settings_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    confirm: &PreviewConfirmation,
) -> laravel::Result<LockedSettingsRow> {
    let row = tx
        .query(
            "SELECT enabled, dps_series, next_dps_number, environment, revision
             FROM firm_nfse_settings WHERE firm_id = $1 FOR UPDATE",
        )
        .bind(firm_id)
        .select_one_as::<(bool, Option<String>, i64, String, i64)>()
        .await?
        .ok_or_else(|| invalid("nfse", "Configure a emissão de NFS-e antes de emitir."))?;
    if !row.0 {
        return Err(invalid("nfse", "A emissão eletrônica de NFS-e está desativada."));
    }
    if row.4 != confirm.settings_revision || row.3 != confirm.environment {
        return Err(invalid(
            "preview",
            "As configurações ou o ambiente de NFS-e mudaram após a prévia. Revise a nova prévia antes de confirmar.",
        ));
    }
    let series = row
        .1
        .filter(|v| !v.is_empty())
        .ok_or_else(|| invalid("dps_series", "Informe a série da DPS/RPS nas configurações de NFS-e."))?;
    Ok(LockedSettingsRow {
        series,
        next_num: row.2,
        env: row.3,
    })
}

async fn resume_or_resend_active_tx(
    tx: &mut Transaction<'_>,
    req: &ClaimInput<'_>,
    doc: ActiveDocRow,
) -> laravel::Result<ClaimedSlot> {
    match doc.status.as_str() {
        "nao_localizada" => reopen_not_found_with_stored_xml_tx(tx, req, doc).await,
        "preparada" if doc.is_stale => resume_stale_prepared_tx(tx, req, doc).await,
        "enviando" if doc.is_stale => {
            promote_stale_sending_tx(tx, req.firm_id, doc.id, doc.revision).await?;
            Err(invalid(
                "nfse",
                "O envio anterior ficou pendente e foi movido para 'incerta'. Consulte o resultado antes de tentar novamente.",
            ))
        }
        other => Err(invalid(
            "nfse",
            &format!(
                "Já existe uma NFS-e com situação '{}' neste ambiente para esta fatura.",
                nfse_status_label_pt_br(other)
            ),
        )),
    }
}

/// An attempt reopened by a late note comes first: nothing is sent until that note is explained.
async fn lock_active_doc_for_env_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
    env: &str,
) -> laravel::Result<Option<ActiveDocRow>> {
    tx.query(
        "SELECT id, provider, environment, status, dps_series, dps_number, dps_id,
                issuer_cnpj, taker_document_encrypted, service_gross_cents, dps_xml_encrypted, nothing_sent, revision,
                (COALESCE(last_request_at, updated_at) < NOW() - make_interval(secs => $4::double precision)) AS is_stale
         FROM nfse_documents
         WHERE firm_id = $1 AND invoice_id = $2 AND environment = $3
           AND status IN ('preparada', 'enviando', 'autorizada', 'incerta', 'nao_localizada', 'cancelando')
         ORDER BY reopened_late DESC, id DESC LIMIT 1 FOR UPDATE",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .bind(env)
    .bind(STALE_INFLIGHT_SECS)
    .select_one_as::<ActiveDocRow>()
    .await
}

/// Resends the EXACT stored signed XML for a `nao_localizada` attempt; refuses if provider,
/// environment, or issuer CNPJ changed (H3, H4, M1).
async fn reopen_not_found_with_stored_xml_tx(
    tx: &mut Transaction<'_>,
    req: &ClaimInput<'_>,
    doc: ActiveDocRow,
) -> laravel::Result<ClaimedSlot> {
    if doc.provider != req.provider.code()
        || doc.environment != req.settings.environment
        || doc.issuer_cnpj != req.cert_cnpj
    {
        return Err(invalid("nfse", req.provider.texts().resend_after_change_refused));
    }
    let stored_xml = doc
        .dps_xml_encrypted
        .as_ref()
        .map(|enc| enc.as_str().to_owned())
        .ok_or_else(|| laravel::abort(500))?;
    mark_not_found_sending_tx(tx, req.firm_id, doc.id, doc.revision, req.actor_id).await?;
    let payload = build_emission_payload(req, &doc.dps_series, doc.dps_number, &doc.environment)?;
    Ok(slot_from_active(doc, payload, Some(stored_xml)))
}

async fn mark_not_found_sending_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE nfse_documents
             SET status = 'enviando', rejection_code = NULL, rejection_message = NULL,
                 rejection_guidance = NULL, issued_by_user_id = $1, nothing_sent = FALSE,
                 last_request_at = NOW(), not_found_confirmed_at = NULL,
                 revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $2 AND id = $3 AND status = 'nao_localizada' AND revision = $4",
        )
        .bind(actor_id)
        .bind(firm_id)
        .bind(doc_id)
        .bind(expected_rev)
        .update()
        .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

fn slot_from_active(doc: ActiveDocRow, payload: NfseEmissionPayload, stored_xml: Option<String>) -> ClaimedSlot {
    ClaimedSlot {
        doc_id: doc.id,
        dps_id: doc.dps_id,
        issuer_cnpj: doc.issuer_cnpj,
        taker_document_digits: doc.taker_document_encrypted.as_ref().map(|v| v.as_str().to_owned()),
        service_gross_cents: doc.service_gross_cents,
        revision: doc.revision + 1,
        payload,
        nothing_sent_before: doc.nothing_sent,
        preexisting_signed_xml: stored_xml,
    }
}

/// Resumes a stale `preparada` row (never marked `enviando`): nothing was sent yet, so we refresh
/// the stored `dps_id`, issuer, taker, and gross amount from today's invoice/settings in the same
/// transaction before signing (B5, H4-resume). The provider follows too: the settings may route the
/// firm to another authority by now, and every later lookup asks the stored one.
async fn resume_stale_prepared_tx(
    tx: &mut Transaction<'_>,
    req: &ClaimInput<'_>,
    doc: ActiveDocRow,
) -> laravel::Result<ClaimedSlot> {
    let payload = build_emission_payload(req, &doc.dps_series, doc.dps_number, &doc.environment)?;
    let dps_id = req
        .provider
        .deterministic_document_id(&payload)
        .map_err(|_| laravel::abort(422))?;
    let taker_doc = req.taker.as_ref().map(|t| t.document_digits.clone());
    update_prepared_snapshot_tx(tx, req, &doc, &dps_id, &payload, taker_doc.as_deref()).await?;
    Ok(ClaimedSlot {
        doc_id: doc.id,
        dps_id,
        issuer_cnpj: payload.issuer_cnpj.clone(),
        taker_document_digits: taker_doc,
        service_gross_cents: payload.service_gross_cents,
        revision: doc.revision + 1,
        payload,
        nothing_sent_before: true,
        preexisting_signed_xml: None,
    })
}

async fn update_prepared_snapshot_tx(
    tx: &mut Transaction<'_>,
    req: &ClaimInput<'_>,
    doc: &ActiveDocRow,
    dps_id: &str,
    payload: &NfseEmissionPayload,
    taker_doc: Option<&str>,
) -> laravel::Result<()> {
    let enc_taker = taker_doc.map(crypt::encrypt_string).transpose()?;
    let updated = tx
        .query(
            "UPDATE nfse_documents
             SET dps_id = $1, issuer_cnpj = $2, taker_document_encrypted = $3, service_gross_cents = $4,
                 issued_by_user_id = $5, certificate_id = $6, provider = $7, revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $8 AND id = $9 AND status = 'preparada' AND revision = $10",
        )
        .bind(dps_id)
        .bind(&payload.issuer_cnpj)
        .bind(enc_taker.as_deref())
        .bind(payload.service_gross_cents)
        .bind(req.actor_id)
        .bind(req.cert_id)
        .bind(req.provider.code())
        .bind(req.firm_id)
        .bind(doc.id)
        .bind(doc.revision)
        .update()
        .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

async fn allocate_new_doc_tx(
    tx: &mut Transaction<'_>,
    req: &ClaimInput<'_>,
    locked: &LockedSettingsRow,
) -> laravel::Result<ClaimedSlot> {
    let taker_doc = req.taker.as_ref().map(|t| t.document_digits.clone());
    let payload = build_emission_payload(req, &locked.series, locked.next_num, &locked.env)?;
    let dps_id = req
        .provider
        .deterministic_document_id(&payload)
        .map_err(|_| laravel::abort(422))?;
    tx.query(
        "UPDATE firm_nfse_settings SET next_dps_number = next_dps_number + 1, updated_at = NOW() WHERE firm_id = $1",
    )
    .bind(req.firm_id)
    .update()
    .await?;
    let doc_id = insert_prepared_doc_tx(tx, req, locked, &dps_id, &payload, taker_doc.as_deref()).await?;
    Ok(ClaimedSlot {
        doc_id,
        dps_id,
        issuer_cnpj: payload.issuer_cnpj.clone(),
        taker_document_digits: taker_doc,
        service_gross_cents: payload.service_gross_cents,
        revision: 0,
        payload,
        nothing_sent_before: true,
        preexisting_signed_xml: None,
    })
}

const INSERT_PREPARED_DOC_SQL: &str = "INSERT INTO nfse_documents (
    firm_id, invoice_id, provider, environment, status, dps_series, dps_number, dps_id,
    issuer_cnpj, taker_document_encrypted, service_gross_cents, certificate_id,
    issued_by_user_id, created_at, updated_at
) VALUES ($1,$2,$3,$4,'preparada',$5,$6,$7,$8,$9,$10,$11,$12,NOW(),NOW()) RETURNING id";

async fn insert_prepared_doc_tx(
    tx: &mut Transaction<'_>,
    req: &ClaimInput<'_>,
    locked: &LockedSettingsRow,
    dps_id: &str,
    payload: &NfseEmissionPayload,
    taker_doc: Option<&str>,
) -> laravel::Result<i64> {
    let enc_taker = taker_doc.map(crypt::encrypt_string).transpose()?;
    tx.query(INSERT_PREPARED_DOC_SQL)
        .bind(req.firm_id)
        .bind(req.invoice_id)
        .bind(req.provider.code())
        .bind(&locked.env)
        .bind(&locked.series)
        .bind(locked.next_num)
        .bind(dps_id)
        .bind(&payload.issuer_cnpj)
        .bind(enc_taker.as_deref())
        .bind(payload.service_gross_cents)
        .bind(req.cert_id)
        .bind(req.actor_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}
