use laravel::console::{Console, command};
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use laravel::model::update;
use laravel::stream::TryStreamExt;

use crate::models::{CourtCredential, LegalCase};

mod frequent;

/// After an APP_KEY rotation (ADR 0014): re-encrypt records still under a key in APP_PREVIOUS_KEYS
/// and recompute CNJ blind indexes with the new key.
#[command("sealed:rotate-keys")]
pub async fn rotate_keys(console: &mut Console) -> laravel::Result<()> {
    // Each stage rotates its records and reports its counts as one part of the final sentence.
    let mut message = rotate_case_text().await?;
    message += &rotate_domicilio_and_crm().await?;
    message += &rotate_firm_records().await?;
    message += &rotate_assistant_records().await?;
    message += &rotate_remaining_records().await?;
    console.success(message);
    Ok(())
}

/// Case text (re-sealed through `write_text`, which also recomputes the CNJ index) and court credentials.
async fn rotate_case_text() -> laravel::Result<String> {
    let mut cases = LegalCase::query().lazy_by_id(100);
    let mut case_count = 0;
    while let Some(mut legal_case) = cases.try_next().await? {
        let text = legal_case.text();
        if text.case_number.is_none() && !legal_case.is_sealed {
            continue;
        }
        let sealed = legal_case.is_sealed;
        legal_case.write_text(text, sealed).await?;
        case_count += 1;
    }
    let reason_count = rotate_sealed_monitoring_reasons().await?;
    let credential_count = rotate_court_credentials().await?;
    Ok(format!(
        "{case_count} processos reindexados/recriptografados, {reason_count} justificativas de monitoramento sigiloso e {credential_count} credenciais recriptografadas, "
    ))
}

async fn rotate_sealed_monitoring_reasons() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        rotate_text_pairs(
            tx,
            "SELECT id, firm_id, sealed_monitoring_reason_encrypted AS first, NULL::text AS second
             FROM legal_cases
             WHERE id > $1 AND sealed_monitoring_reason_encrypted IS NOT NULL
             ORDER BY id LIMIT 100 FOR UPDATE",
            "UPDATE legal_cases SET sealed_monitoring_reason_encrypted = $1
             WHERE $2::text IS NULL AND firm_id = $3 AND id = $4",
        )
        .await
    })
    .await
}

async fn rotate_court_credentials() -> laravel::Result<u64> {
    let mut credentials = CourtCredential::query().lazy_by_id(100);
    let mut credential_count = 0;
    while let Some(mut credential) = credentials.try_next().await? {
        let stale = credential.login.uses_previous_key()
            || credential.password.uses_previous_key()
            || credential.notes.as_ref().is_some_and(|n| n.uses_previous_key());
        if !stale {
            continue;
        }
        let login = credential.login.as_str().to_string();
        let password = credential.password.as_str().to_string();
        let notes = credential.notes.as_deref().cloned();
        update!(credential {
            login: login,
            password: password,
            notes: notes,
        })
        .await?;
        credential_count += 1;
    }
    Ok(credential_count)
}

async fn rotate_domicilio_and_crm() -> laravel::Result<String> {
    // Domicílio Judicial Eletrônico (#82): CPFs, API credentials, process numbers (and their index), opened content.
    let domicilio_count = crate::services::domicilio::keys::rotate().await?;
    let (contact_count, consent_count, interaction_count) = rotate_crm().await?;
    let (opposing_party_count, clearance_count) = rotate_conflict_evidence().await?;
    let frequent_count = frequent::rotate().await?;
    Ok(format!(
        "{domicilio_count} registros do Domicílio atualizados, {contact_count} contatos e \
         {consent_count} registros de consentimento e {interaction_count} interações recriptografados. \
         {opposing_party_count} documentos de partes contrárias e {clearance_count} justificativas recriptografados. \
         {frequent_count} partes contrárias frequentes recriptografadas. "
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
        rotate_text_pairs(
            tx,
            "SELECT id, firm_id, reason_encrypted AS first, NULL::text AS second
             FROM deadline_changes
             WHERE id > $1 AND reason_encrypted IS NOT NULL
             ORDER BY id LIMIT 100 FOR UPDATE",
            "UPDATE deadline_changes SET reason_encrypted = $1
             WHERE $2::text IS NULL AND firm_id = $3 AND id = $4",
        )
        .await
    })
    .await
}

#[derive(db::FromRow)]
struct EncryptedTextPair {
    id: i64,
    firm_id: i64,
    first: Option<Encrypted<String>>,
    second: Option<Encrypted<String>>,
}

/// Rotates an append-only table inside one transaction with its guard trigger disabled. The exclusive table lock
/// is held until the guard is restored and the ciphertext committed.
async fn rotate_append_only(
    disable: &'static str,
    enable: &'static str,
    select: &'static str,
    update: &'static str,
) -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query(disable).statement().await?;
        let rotated = rotate_text_pairs(tx, select, update).await?;
        tx.query(enable).statement().await?;
        Ok(rotated)
    })
    .await
}

async fn rotate_crm() -> laravel::Result<(u64, u64, u64)> {
    let contacts = db::transaction(async |tx| {
        rotate_text_pairs(
            tx,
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
                "SELECT id, firm_id, document AS first, NULL::text AS second FROM opportunity_opposing_parties
             WHERE id > $1 AND document IS NOT NULL ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<EncryptedTextPair>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if let Some(document) = row.first.filter(Encrypted::uses_previous_key) {
                let index = crate::services::crm_conflicts::document_index(row.firm_id, &document)?;
                let ciphertext = crypt::encrypt_string(&document)?;
                tx.query(
                    "UPDATE opportunity_opposing_parties SET document = $1, document_index = $2
                     WHERE firm_id = $3 AND id = $4",
                )
                .bind(ciphertext)
                .bind(index)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
        }
    }
}

#[derive(db::FromRow)]
struct ConflictRecordKeys {
    id: i64,
    firm_id: i64,
    subject_name: Option<Encrypted<String>>,
    opposing_party_names: Option<Encrypted<String>>,
    subject_document: Option<Encrypted<String>>,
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
    let encrypter = crypt::Encrypter::from_config(&laravel::config().app)?;
    let current_only = crypt::Encrypter::new(encrypter.key(), encrypter.cipher())?;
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
            if rotate_conflict_record(tx, &encrypter, &current_only, row).await? {
                rotated += 1;
            }
        }
    }
}

/// Re-encrypts one conflict record's names, documents and indexes; returns whether anything changed.
async fn rotate_conflict_record(
    tx: &mut Transaction<'_>,
    encrypter: &crypt::Encrypter,
    current_only: &crypt::Encrypter,
    mut row: ConflictRecordKeys,
) -> laravel::Result<bool> {
    let subject_name = rewrap(row.subject_name)?;
    let party_names = rewrap(row.opposing_party_names)?;
    let mut subject_document = None;
    let mut subject_index = None;
    if let Some(document) = row.subject_document.filter(Encrypted::uses_previous_key) {
        subject_index = Some(crate::services::crm_conflicts::document_index(row.firm_id, &document)?);
        subject_document = Some(crypt::encrypt_string(&document)?);
    }
    let parties_changed = rotate_party_documents(&mut row.opposing_parties, row.firm_id, encrypter, current_only)?;
    if subject_name.is_none() && party_names.is_none() && subject_document.is_none() && !parties_changed {
        return Ok(false);
    }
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

/// Re-encrypts the documents of the JSON opposing parties that are still under a previous key.
fn rotate_party_documents(
    parties: &mut serde_json::Value,
    firm_id: i64,
    encrypter: &crypt::Encrypter,
    current_only: &crypt::Encrypter,
) -> laravel::Result<bool> {
    let mut changed = false;
    for party in parties.as_array_mut().into_iter().flatten() {
        let Some(ciphertext) = party["document"].as_str() else {
            continue;
        };
        let document = encrypter.decrypt_string(ciphertext).map_err(laravel::Error::from)?;
        if current_only.decrypt_string(ciphertext).is_err() {
            party["document"] = crypt::encrypt_string(&document)?.into();
            party["document_index"] = crate::services::crm_conflicts::document_index(firm_id, &document)?.into();
            changed = true;
        }
    }
    Ok(changed)
}

async fn rotate_proposals() -> laravel::Result<(u64, u64)> {
    db::transaction(async |tx| {
        // The exclusive lock keeps the guard enabled for every other session.
        tx.query("ALTER TABLE proposals DISABLE TRIGGER guard_proposal_version")
            .statement()
            .await?;
        let proposals = rotate_text_pairs(
            tx,
            "SELECT id, firm_id, terms AS first, issuance AS second FROM proposals
             WHERE id > $1 ORDER BY id LIMIT 100",
            "UPDATE proposals SET terms = COALESCE($1, terms), issuance = COALESCE($2, issuance)
             WHERE firm_id = $3 AND id = $4",
        )
        .await?;
        tx.query("ALTER TABLE proposals ENABLE TRIGGER guard_proposal_version")
            .statement()
            .await?;

        let templates = rotate_text_pairs(
            tx,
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

async fn rotate_text_pairs(
    tx: &mut Transaction<'_>,
    select: &'static str,
    update: &'static str,
) -> laravel::Result<u64> {
    let mut after_id = 0;
    let mut rotated = 0;
    loop {
        // Key maintenance scans every tenant. Updates match both the tenant and row from the scan.
        let rows = tx.query(select).bind(after_id).select_as::<EncryptedTextPair>().await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            let first = rewrap(row.first)?;
            let second = rewrap(row.second)?;
            if first.is_some() || second.is_some() {
                tx.query(update)
                    .bind(first)
                    .bind(second)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }
    }
}

fn rewrap(value: Option<Encrypted<String>>) -> laravel::Result<Option<String>> {
    value
        .filter(Encrypted::uses_previous_key)
        .map(|value| crypt::encrypt_string(value.as_str()))
        .transpose()
}
