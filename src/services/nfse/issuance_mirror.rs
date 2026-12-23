//! Fills an invoice whose authorized note could not be copied to it, without any network call: from the
//! stored XML, or with the date an administrator read on the portal when the XML has none (#439, #459).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::{Firm, FirmPolicy, User};

use super::contract::ProviderTexts;
use super::issuance::current_sao_paulo_iso;
use super::issuance_close::AttemptRef;
use super::issuance_finalize::{audit_nfse_event, lock_invoice_has_mirror_tx, sync_authorized_to_invoice_tx};
use super::issuance_locks::{audit_document_tx, share_firm_tx};
use super::note_verify::extract_iso_date_prefix;
use super::provider::NfseProvider;
use super::state_notes::CODE_MISSING_ISSUE_DATE;

#[derive(db::FromRow)]
struct StoredNoteRow {
    provider: String,
    fills_invoice: bool,
    nfse_number: Option<String>,
    access_key: Option<String>,
    authorized_xml_encrypted: Option<Encrypted<String>>,
    /// The day before ActaZ created the document: its note cannot be older.
    earliest_date: String,
}

impl StoredNoteRow {
    fn xml(&self) -> laravel::Result<&str> {
        self.authorized_xml_encrypted
            .as_ref()
            .map(|xml| xml.as_str())
            .ok_or_else(|| laravel::abort_with(500, "NFS-e autorizada sem XML armazenado."))
    }
}

enum MirrorRepair {
    Done,
    NoReadableDate(&'static ProviderTexts),
}

/// Repairs a `producao` `autorizada` note whose `invoices.nsfe_*` mirror is empty from the stored
/// encrypted XML, with ZERO network calls. Locks `invoices` first, then `nfse_documents`.
pub(super) async fn repair_invoice_mirror(
    firm_id: i64,
    invoice_id: i64,
    document_id: i64,
    actor_id: i64,
) -> laravel::Result<()> {
    let note = AttemptRef {
        firm_id,
        invoice_id,
        document_id,
    };
    let repair = db::transaction(async |tx| repair_from_xml_tx(tx, note).await).await?;
    if let MirrorRepair::NoReadableDate(texts) = repair {
        flag_missing_date(note, texts).await?;
        return Err(invalid("nfse", texts.missing_issue_date_on_repair));
    }
    let meta = json!({ "invoice_id": invoice_id, "nfse_document_id": document_id });
    audit_nfse_event(firm_id, actor_id, document_id, "finance.nfse.mirror_repaired", meta).await;
    Ok(())
}

async fn repair_from_xml_tx(tx: &mut Transaction<'_>, note: AttemptRef) -> laravel::Result<MirrorRepair> {
    if lock_invoice_has_mirror_tx(tx, note.firm_id, note.invoice_id).await? {
        return Ok(MirrorRepair::Done);
    }
    let row = lock_note_tx(tx, note).await?.ok_or_else(|| laravel::abort(409))?;
    if !row.fills_invoice {
        return Err(laravel::abort(409));
    }
    let provider = original_provider(note.firm_id, &row)?;
    let Some(issued_on) = provider.issued_on_date_from_xml(row.xml()?) else {
        return Ok(MirrorRepair::NoReadableDate(provider.texts()));
    };
    fill_invoice_tx(tx, note, &row, &issued_on).await?;
    Ok(MirrorRepair::Done)
}

/// Stores the date an administrator read on the portal, for a note whose XML has none that can be read.
/// A date in the XML always wins, so a different typed one is refused.
pub async fn record_issue_date(firm: &Firm, note: AttemptRef, typed_date: &str, actor: &User) -> laravel::Result<()> {
    if !FirmPolicy::manage_site_identity(actor, firm).await {
        return Err(laravel::abort_with(
            403,
            "Apenas administradores do escritório podem informar a data de emissão da NFS-e.",
        ));
    }
    db::transaction(async |tx| {
        share_firm_tx(tx, note.firm_id).await?;
        let has_mirror = lock_invoice_has_mirror_tx(tx, note.firm_id, note.invoice_id).await?;
        let row = lock_note_tx(tx, note).await?.ok_or_else(|| laravel::abort(404))?;
        if has_mirror || !row.fills_invoice {
            return Err(invalid(
                "issued_on",
                "Esta nota não está aguardando a data de emissão. Atualize a página.",
            ));
        }
        let issued_on = checked_date(note.firm_id, &row, typed_date)?;
        fill_invoice_tx(tx, note, &row, &issued_on).await?;
        let subject = (note.invoice_id, note.document_id);
        audit_document_tx(tx, note.firm_id, actor.id, subject, "finance.nfse.issue_date_recorded").await
    })
    .await
}

fn checked_date(firm_id: i64, row: &StoredNoteRow, typed: &str) -> laravel::Result<String> {
    let date = extract_iso_date_prefix(typed)
        .filter(|date| date == typed.trim())
        .ok_or_else(|| invalid("issued_on", "Informe uma data válida."))?;
    if let Some(written) = original_provider(firm_id, row)?.issued_on_date_from_xml(row.xml()?)
        && written != date
    {
        let message = format!("O XML da nota informa outra data de emissão: {}.", br_date(&written));
        return Err(invalid("issued_on", &message));
    }
    let today = current_sao_paulo_iso();
    if date.as_str() < row.earliest_date.as_str() || date.as_str() > today.get(..10).unwrap_or_default() {
        let earliest = br_date(&row.earliest_date);
        let message = format!("Informe uma data entre {earliest} e hoje. Confira a data no portal.");
        return Err(invalid("issued_on", &message));
    }
    Ok(date)
}

fn br_date(iso: &str) -> String {
    iso.split('-').rev().collect::<Vec<_>>().join("/")
}

fn original_provider(firm_id: i64, row: &StoredNoteRow) -> laravel::Result<std::sync::Arc<dyn NfseProvider>> {
    super::resolve_provider_by_code(firm_id, &row.provider)
        .ok_or_else(|| invalid("nfse", "O provedor original desta NFS-e não está disponível."))
}

async fn lock_note_tx(tx: &mut Transaction<'_>, note: AttemptRef) -> laravel::Result<Option<StoredNoteRow>> {
    tx.query(
        "SELECT provider, (environment = 'producao' AND status = 'autorizada') AS fills_invoice,
                nfse_number, access_key, authorized_xml_encrypted,
                ((created_at AT TIME ZONE 'America/Sao_Paulo')::date - 1)::text AS earliest_date
         FROM nfse_documents
         WHERE firm_id = $1 AND invoice_id = $2 AND id = $3 FOR UPDATE",
    )
    .bind(note.firm_id)
    .bind(note.invoice_id)
    .bind(note.document_id)
    .select_one_as::<StoredNoteRow>()
    .await
}

async fn fill_invoice_tx(
    tx: &mut Transaction<'_>,
    note: AttemptRef,
    row: &StoredNoteRow,
    issued_on: &str,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(row.xml()?)?;
    let number = row.nfse_number.as_deref().or(row.access_key.as_deref());
    sync_authorized_to_invoice_tx(tx, note.firm_id, note.invoice_id, number, issued_on, &enc_xml).await?;
    tx.query(
        "UPDATE nfse_documents
         SET rejection_code = NULL, rejection_message = NULL, rejection_guidance = NULL,
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(note.firm_id)
    .bind(note.document_id)
    .update()
    .await?;
    Ok(())
}

/// The page then offers the date instead of the same repair again.
async fn flag_missing_date(note: AttemptRef, texts: &ProviderTexts) -> laravel::Result<()> {
    let (msg, guidance) = (texts.missing_issue_date.message, texts.missing_issue_date.guidance);
    db::query!(
        "UPDATE nfse_documents
         SET rejection_code = {CODE_MISSING_ISSUE_DATE}, rejection_message = {msg}, rejection_guidance = {guidance},
             revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {note.firm_id} AND id = {note.document_id} AND status = 'autorizada'"
    )
    .update()
    .await?;
    Ok(())
}
