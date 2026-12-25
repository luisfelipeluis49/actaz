mod cases;

use std::collections::BTreeMap;

use laravel::console::{Console, command};
use laravel::crypt;
use laravel::db::{self, Transaction};

use crate::support::key_rotation::{
    SkippedValues, open, rewrap, rotate_column_in_batches, rotate_pairs_in_batches, skipping_unreadable,
};

/// How many IDs of one table the command prints. A second run shows the next ones once these are repaired.
const MAX_PRINTED_IDS: usize = 200;

/// After an APP_KEY rotation (ADR 0014): re-encrypt records still under a key in APP_PREVIOUS_KEYS
/// and recompute CNJ blind indexes with the new key. A value that no key opens stays as it is, and the command then
/// ends with exit code 1.
#[command("sealed:rotate-keys")]
pub async fn rotate_keys(console: &mut Console) -> laravel::Result<u8> {
    let (message, skipped) = skipping_unreadable(rotate_everything()).await?;
    if skipped.is_empty() {
        console.success(message);
        return Ok(0);
    }
    console.info(message);
    report_skipped(console, &skipped);
    Ok(1)
}

/// Tables, counts and IDs. Never a stored value.
fn report_skipped(console: &mut Console, skipped: &BTreeMap<&'static str, SkippedValues>) {
    for (table, values) in skipped {
        let ids: Vec<&str> = values.ids().take(MAX_PRINTED_IDS).collect();
        let more = values.ids().len() - ids.len();
        let rest = if more > 0 {
            format!(" e mais {more}")
        } else {
            String::new()
        };
        console.line(format!(
            "{table}: {} ilegíveis, registros {}{rest}",
            values.values,
            ids.join(", ")
        ));
    }
    let total: u64 = skipped.values().map(|values| values.values).sum();
    console.error(format!(
        "{total} valores não puderam ser lidos com APP_KEY nem com APP_PREVIOUS_KEYS e ficaram como estavam. \
         Mantenha a chave antiga em APP_PREVIOUS_KEYS, corrija os registros listados e rode o comando de novo."
    ));
}

async fn rotate_everything() -> laravel::Result<String> {
    // Each stage rotates its records and reports its counts as one part of the final sentence.
    let mut message = cases::rotate().await?;
    message += &rotate_domicilio_and_crm().await?;
    message += &rotate_firm_records().await?;
    message += &rotate_assistant_records().await?;
    message += &rotate_remaining_records().await?;
    Ok(message)
}

async fn rotate_domicilio_and_crm() -> laravel::Result<String> {
    // Domicílio Judicial Eletrônico (#82): CPFs, API credentials, process numbers (and their index), opened content.
    let domicilio_count = crate::services::domicilio::keys::rotate().await?;
    let (contact_count, consent_count, interaction_count) = rotate_crm().await?;
    let (opposing_party_count, clearance_count) = rotate_conflict_evidence().await?;
    Ok(format!(
        "{domicilio_count} registros do Domicílio atualizados, {contact_count} contatos e \
         {consent_count} registros de consentimento e {interaction_count} interações recriptografados. \
         {opposing_party_count} documentos de partes contrárias e {clearance_count} justificativas recriptografados. "
    ))
}

async fn rotate_firm_records() -> laravel::Result<String> {
    let (proposal_count, template_count) = rotate_proposals().await?;
    let conflict_record_count = rotate_conflict_records().await?;
    let (finance_account_count, finance_description_count, bank_memo_count) =
        crate::services::finance::rotate_encrypted_fields().await?;
    let client_fund_count = crate::services::client_funds::rotate_encrypted_fields().await?;
    let time_entry_count = crate::services::timesheets::rotate_descriptions().await?;
    let invoice_text_count = crate::services::invoicing::rotate_encrypted_text().await?;
    let (case_expense_count, case_expense_receipt_count) =
        crate::services::case_expenses::rotate_encrypted_fields().await?;
    let vault_count = crate::services::vault::rotate_encrypted_fields().await?;
    let payment_count = crate::services::payments::rotate_encrypted_fields().await?;
    Ok(format!(
        "{proposal_count} propostas, {template_count} modelos, {conflict_record_count} registros de conflito e \
         {finance_account_count} contas financeiras, {finance_description_count} descrições e {bank_memo_count} históricos bancários recriptografados, \
         {time_entry_count} lançamentos de horas, {invoice_text_count} textos de faturamento, {case_expense_count} despesas, \
         {case_expense_receipt_count} comprovantes, {vault_count} documentos do Cofre, {client_fund_count} registros de valores de terceiros, {payment_count} dados de cobrança, "
    ))
}

async fn rotate_assistant_records() -> laravel::Result<String> {
    let tax_proceeding_note_count = crate::services::finance_books::rotate_encrypted_fields().await?;
    let case_fee_count = crate::services::case_fees::rotate_encrypted_fields().await?;
    let (rag_chunk_count, firm_memory_count) = crate::services::rag::rotate_encrypted_fields().await?;
    let agent_runtime_count = Box::pin(crate::services::agent_runtime::rotate_encrypted_fields()).await?;
    let connector_count = crate::services::connectors::rotation::rotate_encrypted_fields().await?;
    let doc_validation_count = crate::services::document_validation::rotate_encrypted_fields().await?;
    Ok(format!(
        "{tax_proceeding_note_count} notas de processo fiscal, documentos fiscais de clientes, {case_fee_count} referências de honorários, \
         {rag_chunk_count} fragmentos RAG, {firm_memory_count} memórias do escritório, {agent_runtime_count} registros do Assistente, \
         {connector_count} tokens de conectores, {doc_validation_count} registros de validação documental e "
    ))
}

async fn rotate_remaining_records() -> laravel::Result<String> {
    let portal_count = crate::services::portal::rotate_encrypted_fields().await?;
    let whatsapp_count = crate::services::whatsapp::retention::rotate_encrypted_fields().await?;
    let lgpd_request_count = crate::services::lgpd_requests::rotate_encrypted_fields().await?;
    let security_count = crate::services::security_hardening::rotate_encrypted_fields().await?;
    let obligation_count = crate::services::document_obligations::rotate_encrypted_fields().await?;
    let signature_count = crate::services::signing::rotate_encrypted_fields().await?;
    let process_count = crate::services::process_monitoring::rotate_encrypted_fields().await?;
    let document_generation_count =
        crate::services::document_templates::key_rotation::rotate_encrypted_fields().await?;
    let match_key_count = crate::services::contact_match_keys::rotate_all().await?;
    let marketing_inquiry_count = crate::models::marketing_inquiry::rotate_encrypted_fields().await?;
    let webhook_count = crate::services::webhooks_outbound::rotate_encrypted_fields().await?;
    let mail_outbox_count = crate::services::mail_outbox::rotate_encrypted_fields().await?;
    let filing_package_count = crate::services::court_filing::rotate_encrypted_fields().await?;
    let explanation_count = crate::services::case_act_explanations::rotate_encrypted_fields().await?;
    let nfse_count = crate::services::nfse::rotate_encrypted_fields().await?;
    let deadline_change_count = rotate_deadline_changes().await?;
    Ok(format!(
        "{portal_count} registros do Portal do Cliente, {whatsapp_count} registros do WhatsApp, \
         {lgpd_request_count} registros de solicitações LGPD, {security_count} registros de segurança/governança, {obligation_count} vencimentos, {signature_count} signatários, {process_count} registros de monitoramento de processos, {document_generation_count} valores de minutas, {match_key_count} índices de contatos, {marketing_inquiry_count} pedidos comerciais, {webhook_count} webhooks de saída, {mail_outbox_count} e-mails da fila de saída, {filing_package_count} pacotes de peticionamento, {explanation_count} explicações de atos processuais, {deadline_change_count} motivos de alteração de prazos e {nfse_count} registros de NFS-e/certificados recriptografados."
    ))
}

/// The reasons in the history of deadlines (#519, ADR 0097).
async fn rotate_deadline_changes() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        rotate_column_in_batches(
            tx,
            "deadline_changes",
            "SELECT id, firm_id, reason_encrypted FROM deadline_changes
             WHERE id > $1 AND reason_encrypted IS NOT NULL
             ORDER BY id LIMIT 100 FOR UPDATE",
            "UPDATE deadline_changes SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3",
        )
        .await
    })
    .await
}

/// Rotates an append-only table inside one transaction with its guard trigger disabled. The exclusive table lock
/// is held until the guard is restored and the ciphertext committed.
async fn rotate_append_only(
    table: &'static str,
    disable: &'static str,
    enable: &'static str,
    select: &'static str,
    update: &'static str,
) -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query(disable).statement().await?;
        let rotated = rotate_pairs_in_batches(tx, table, select, update).await?;
        tx.query(enable).statement().await?;
        Ok(rotated)
    })
    .await
}

async fn rotate_crm() -> laravel::Result<(u64, u64, u64)> {
    let contacts = db::transaction(async |tx| {
        rotate_pairs_in_batches(
            tx,
            "contacts",
            "SELECT id, firm_id, subject AS first, description AS second FROM contacts
             WHERE id > $1 AND (subject IS NOT NULL OR description IS NOT NULL)
             ORDER BY id LIMIT 100 FOR UPDATE",
            "UPDATE contacts SET subject = COALESCE($1, subject), description = COALESCE($2, description)
             WHERE firm_id = $3 AND id = $4",
        )
        .await
    })
    .await?;

    // ALTER TABLE holds an exclusive lock through commit, so other sessions always see the guard enabled.
    let consents = rotate_append_only(
        "contact_consents",
        "ALTER TABLE contact_consents DISABLE TRIGGER contact_consents_append_only",
        "ALTER TABLE contact_consents ENABLE TRIGGER contact_consents_append_only",
        "SELECT id, firm_id, ip_address AS first, user_agent AS second FROM contact_consents
         WHERE id > $1 AND (ip_address IS NOT NULL OR user_agent IS NOT NULL)
         ORDER BY id LIMIT 100",
        "UPDATE contact_consents SET ip_address = COALESCE($1, ip_address), user_agent = COALESCE($2, user_agent)
         WHERE firm_id = $3 AND id = $4",
    )
    .await?;
    let interactions = rotate_append_only(
        "contact_interactions",
        "ALTER TABLE contact_interactions DISABLE TRIGGER contact_interactions_append_only",
        "ALTER TABLE contact_interactions ENABLE TRIGGER contact_interactions_append_only",
        "SELECT id, firm_id, summary AS first, NULL::text AS second FROM contact_interactions
         WHERE id > $1 AND summary IS NOT NULL ORDER BY id LIMIT 100",
        "UPDATE contact_interactions SET summary = $1
         WHERE $2::text IS NULL AND firm_id = $3 AND id = $4",
    )
    .await?;

    Ok((contacts, consents, interactions))
}

async fn rotate_conflict_evidence() -> laravel::Result<(u64, u64)> {
    let parties = db::transaction(async |tx| rotate_opposing_party_documents(tx).await).await?;
    let clearances = rotate_append_only(
        "conflict_clearances",
        "ALTER TABLE conflict_clearances DISABLE TRIGGER conflict_clearances_append_only",
        "ALTER TABLE conflict_clearances ENABLE TRIGGER conflict_clearances_append_only",
        "SELECT id, firm_id, justification AS first, NULL::text AS second FROM conflict_clearances
         WHERE id > $1 ORDER BY id LIMIT 100",
        "UPDATE conflict_clearances SET justification = $1 WHERE $2::text IS NULL AND firm_id = $3 AND id = $4",
    )
    .await?;
    Ok((parties, clearances))
}

/// Re-encrypts the opposing parties' documents and recomputes their blind index.
async fn rotate_opposing_party_documents(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0;
    let mut rotated = 0;
    loop {
        // Rotation scans all tenants and updates each row through the firm it belongs to.
        let rows = tx
            .query(
                "SELECT id, firm_id, document FROM opportunity_opposing_parties
                 WHERE id > $1 AND document IS NOT NULL ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<(i64, i64, String)>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for (id, firm_id, stored) in rows {
            after_id = id;
            let Some(document) = rotated_document("opportunity_opposing_parties", id, firm_id, Some(&stored))? else {
                continue;
            };
            tx.query(
                "UPDATE opportunity_opposing_parties SET document = $1, document_index = $2
                 WHERE firm_id = $3 AND id = $4",
            )
            .bind(document.ciphertext)
            .bind(document.index)
            .bind(firm_id)
            .bind(id)
            .update()
            .await?;
            rotated += 1;
        }
    }
}

/// A CPF or CNPJ under the current key, with the blind index that this key gives.
struct RotatedDocument {
    ciphertext: String,
    index: String,
}

/// `None` for a document that is already under the current key and for one that no key opens. Its index stays too.
fn rotated_document(
    table: &'static str,
    id: i64,
    firm_id: i64,
    stored: Option<&str>,
) -> laravel::Result<Option<RotatedDocument>> {
    let Some(document) = open(table, id, stored)?.filter(|document| document.stale) else {
        return Ok(None);
    };
    Ok(Some(RotatedDocument {
        ciphertext: crypt::encrypt_string(&document.text)?,
        index: crate::services::crm_conflicts::document_index(firm_id, &document.text)?,
    }))
}

const CONFLICT_RECORDS: &str = "crm_conflict_records";

#[derive(db::FromRow)]
struct ConflictRecordKeys {
    id: i64,
    firm_id: i64,
    subject_name: Option<String>,
    opposing_party_names: Option<String>,
    subject_document: Option<String>,
    opposing_parties: serde_json::Value,
}

async fn rotate_conflict_records() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.crm_conflict_rotation = 'on'")
            .statement()
            .await?;
        rotate_conflict_batches(tx).await
    })
    .await
}

async fn rotate_conflict_batches(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0;
    let mut rotated = 0;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, subject_name, opposing_party_names, subject_document, opposing_parties
             FROM crm_conflict_records WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<ConflictRecordKeys>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if rotate_conflict_record(tx, row).await? {
                rotated += 1;
            }
        }
    }
}

/// Re-encrypts one conflict record's names, documents and indexes; returns whether anything changed.
async fn rotate_conflict_record(tx: &mut Transaction<'_>, mut row: ConflictRecordKeys) -> laravel::Result<bool> {
    let subject_name = rewrap(CONFLICT_RECORDS, row.id, row.subject_name.as_deref())?;
    let party_names = rewrap(CONFLICT_RECORDS, row.id, row.opposing_party_names.as_deref())?;
    let document = rotated_document(CONFLICT_RECORDS, row.id, row.firm_id, row.subject_document.as_deref())?;
    let parties_changed = rotate_party_documents(&mut row)?;
    if subject_name.is_none() && party_names.is_none() && document.is_none() && !parties_changed {
        return Ok(false);
    }
    let (subject_document, subject_index) = document.map(|document| (document.ciphertext, document.index)).unzip();
    tx.query(
        "UPDATE crm_conflict_records SET subject_name = COALESCE($1, subject_name),
         opposing_party_names = COALESCE($2, opposing_party_names),
         subject_document = COALESCE($3, subject_document),
         subject_document_index = COALESCE($4, subject_document_index),
         opposing_parties = $5 WHERE firm_id = $6 AND id = $7",
    )
    .bind(subject_name)
    .bind(party_names)
    .bind(subject_document)
    .bind(subject_index)
    .bind(row.opposing_parties)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}

/// Re-encrypts the documents of the JSON opposing parties that are still under a previous key. A document that no key
/// opens stays in the list as it is, next to the other parties.
fn rotate_party_documents(row: &mut ConflictRecordKeys) -> laravel::Result<bool> {
    let mut changed = false;
    for party in row.opposing_parties.as_array_mut().into_iter().flatten() {
        let Some(document) = rotated_document(CONFLICT_RECORDS, row.id, row.firm_id, party["document"].as_str())?
        else {
            continue;
        };
        party["document"] = document.ciphertext.into();
        party["document_index"] = document.index.into();
        changed = true;
    }
    Ok(changed)
}

async fn rotate_proposals() -> laravel::Result<(u64, u64)> {
    db::transaction(async |tx| {
        // The exclusive lock keeps the guard enabled for every other session.
        tx.query("ALTER TABLE proposals DISABLE TRIGGER guard_proposal_version")
            .statement()
            .await?;
        let proposals = rotate_pairs_in_batches(
            tx,
            "proposals",
            "SELECT id, firm_id, terms AS first, issuance AS second FROM proposals
             WHERE id > $1 ORDER BY id LIMIT 100",
            "UPDATE proposals SET terms = COALESCE($1, terms), issuance = COALESCE($2, issuance)
             WHERE firm_id = $3 AND id = $4",
        )
        .await?;
        tx.query("ALTER TABLE proposals ENABLE TRIGGER guard_proposal_version")
            .statement()
            .await?;

        let templates = rotate_pairs_in_batches(
            tx,
            "proposal_templates",
            "SELECT id, firm_id, defaults AS first, NULL::text AS second FROM proposal_templates
             WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE",
            "UPDATE proposal_templates SET defaults = $1
             WHERE $2::text IS NULL AND firm_id = $3 AND id = $4",
        )
        .await?;
        Ok((proposals, templates))
    })
    .await
}
