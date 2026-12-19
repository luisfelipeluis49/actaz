use laravel::db;

use super::Scope;

/// Erases the Vault documents and versions of finally archived cases. Returns the storage objects to delete after
/// the commit and the number of documents erased.
pub(super) async fn erase(s: &Scope) -> laravel::Result<(Vec<(String, String)>, u64)> {
    let version_objects = lock_erasable_versions(s).await?;
    erase_versions(s).await?;
    let mut vault_objects = erase_documents(s).await?;
    scrub_generations(s).await?;
    let erased_doc_count = vault_objects.len() as u64;
    vault_objects.extend(version_objects);
    purge_rag_chunks(s).await?;
    delete_firm_memories(s).await?;
    Ok((vault_objects, erased_doc_count))
}

async fn lock_erasable_versions(s: &Scope) -> laravel::Result<Vec<(String, String)>> {
    let (today, cutoff, case_id, firm_id, finals) = s.parts();
    let _locked_proofs = db::query!(
            "SELECT fp.firm_id,fp.id
             FROM filing_proofs fp
             JOIN vault_documents d ON d.firm_id=fp.firm_id AND d.source_filing_proof_id=fp.id
             JOIN legal_cases c ON c.id=d.legal_case_id AND c.firm_id=d.firm_id
             WHERE d.erased_at IS NULL AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL
               AND c.closed_on < {cutoff} AND ({case_id}::bigint IS NULL OR (c.id={case_id} AND c.firm_id={firm_id}))
               AND NOT d.legal_hold AND (d.retention_ends_on IS NULL OR d.retention_ends_on < {today}) AND fp.erased_at IS NULL
             ORDER BY fp.firm_id,fp.id FOR UPDATE OF fp"
        )
        .select_as::<(i64, i64)>()
        .await?;

    let version_objects = db::query!(
            "SELECT v.disk, v.storage_path
             FROM vault_document_versions v
             JOIN vault_documents d ON d.firm_id = v.firm_id AND d.id = v.document_id
             JOIN legal_cases c ON c.id = d.legal_case_id AND c.firm_id = d.firm_id
             WHERE d.erased_at IS NULL AND v.erased_at IS NULL
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL
               AND c.closed_on < {cutoff} AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))
               AND NOT d.legal_hold AND (d.retention_ends_on IS NULL OR d.retention_ends_on < {today}) 
               AND (d.source_filing_proof_id IS NULL OR EXISTS (
                 SELECT 1 FROM filing_proofs fp WHERE fp.firm_id = d.firm_id AND fp.id = d.source_filing_proof_id
                   AND fp.erased_at IS NULL AND fp.source_cleanup_pending = FALSE
                   AND fp.disk = d.disk AND fp.storage_path = d.storage_path
               ))
             FOR UPDATE OF v"
        )
        .select_as::<(String, String)>()
        .await?;
    Ok(version_objects)
}

async fn erase_versions(s: &Scope) -> laravel::Result<u64> {
    let (today, cutoff, case_id, firm_id, finals) = s.parts();
    db::query!(
            "UPDATE vault_document_versions v
             SET data_key_encrypted = '',
                 change_note_encrypted = NULL,
                 storage_path = 'erased/versions/' || v.firm_id::text || '/' || v.id::text,
                 erased_at = now()
             FROM vault_documents d, legal_cases c
             WHERE v.firm_id = d.firm_id AND v.document_id = d.id
               AND c.id = d.legal_case_id AND c.firm_id = d.firm_id
               AND d.erased_at IS NULL AND v.erased_at IS NULL
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL
               AND c.closed_on < {cutoff} AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))
               AND NOT d.legal_hold AND (d.retention_ends_on IS NULL OR d.retention_ends_on < {today}) AND (d.source_filing_proof_id IS NULL OR EXISTS (
                 SELECT 1 FROM filing_proofs fp WHERE fp.firm_id = d.firm_id AND fp.id = d.source_filing_proof_id
                   AND fp.erased_at IS NULL AND fp.source_cleanup_pending = FALSE
                   AND fp.disk = d.disk AND fp.storage_path = d.storage_path
               ))"
        )
        .update()
        .await
}

/// The proof tombstone and Vault unlink commit together. A pending legacy cleanup keeps its link for a retry.
async fn erase_documents(s: &Scope) -> laravel::Result<Vec<(String, String)>> {
    let (today, cutoff, case_id, firm_id, finals) = s.parts();
    db::query!(
            "WITH eligible AS (
                SELECT d.firm_id,d.id,d.disk,d.storage_path,d.source_filing_proof_id
                FROM vault_documents d JOIN legal_cases c ON c.id=d.legal_case_id AND c.firm_id=d.firm_id
                WHERE d.erased_at IS NULL AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL
                  AND c.closed_on < {cutoff} AND ({case_id}::bigint IS NULL OR (c.id={case_id} AND c.firm_id={firm_id}))
                  AND NOT d.legal_hold AND (d.retention_ends_on IS NULL OR d.retention_ends_on < {today}) AND (d.source_filing_proof_id IS NULL OR EXISTS (
                    SELECT 1 FROM filing_proofs fp WHERE fp.firm_id=d.firm_id AND fp.id=d.source_filing_proof_id
                      AND fp.erased_at IS NULL AND fp.source_cleanup_pending=FALSE
                      AND fp.disk=d.disk AND fp.storage_path=d.storage_path
                  ))
             ), erased_proofs AS (
                UPDATE filing_proofs fp SET erased_at=now(),protocol_number='',return_reason=NULL,
                    disk='vault',storage_path='erased/proofs/'||fp.firm_id::text||'/'||fp.id::text, size=1,mime='application/pdf',
                    sha256='e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
                    is_encrypted=FALSE,source_cleanup_pending=FALSE,source_cleanup_disk=NULL,source_cleanup_path=NULL,
                    updated_at=now()
                FROM eligible e WHERE e.firm_id=fp.firm_id AND e.source_filing_proof_id=fp.id
                  AND fp.erased_at IS NULL
                RETURNING fp.firm_id,fp.id
             )
             UPDATE vault_documents d SET title_encrypted='',kind='other',legal_case_id=NULL,contact_id=NULL,
                uploaded_by_id=NULL,retention_obligation=FALSE, lifecycle_state='descartado',
                digitized_by_name_encrypted=NULL,digitization_process_encrypted=NULL,legal_hold_reason_encrypted=NULL,
                storage_path='erased/'||d.firm_id::text||'/'||d.id::text, data_key_encrypted='',mime_type='application/pdf',size_bytes=1,
                sha256='e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
                source_filing_proof_id=NULL,transcript_encrypted=NULL,transcript_model=NULL,transcribed_at=NULL,
                external_connector=NULL,external_drive_id=NULL,external_item_id=NULL,external_etag=NULL,
                deleted_at=COALESCE(d.deleted_at,now()),updated_at=now(),erased_at=now()
             FROM eligible e WHERE d.firm_id=e.firm_id AND d.id=e.id
               AND (e.source_filing_proof_id IS NULL OR EXISTS (
                   SELECT 1 FROM erased_proofs p WHERE p.firm_id=e.firm_id AND p.id=e.source_filing_proof_id
               ))
             RETURNING e.disk,e.storage_path",
        )
        .select_as::<(String, String)>()
        .await
}

async fn scrub_generations(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
    // Drafts generated from templates keep merge-field values (client name, CPF/CNPJ) only while their Vault document
    // exists, the same scrub `vault::erase_document_in` applies (ADR 0066). A draft with no document dies with its case.
    db::query!(
            "UPDATE document_generations g SET values_encrypted = NULL, scrubbed_at = now()
             WHERE g.values_encrypted IS NOT NULL AND (
                 EXISTS (SELECT 1 FROM vault_documents d WHERE d.firm_id = g.firm_id AND d.id = g.vault_document_id
                     AND d.erased_at IS NOT NULL)
                 OR (g.vault_document_id IS NULL AND EXISTS (SELECT 1 FROM legal_cases c WHERE c.id = g.legal_case_id
                     AND c.firm_id = g.firm_id AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL
                     AND c.closed_on < {cutoff} AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))))
             )"
        )
        .update()
        .await
}

async fn purge_rag_chunks(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
    db::query!(
        "DELETE FROM rag_chunks rc
             WHERE (
                 rc.source_type = 'vault_document'
                 AND EXISTS (
                     SELECT 1 FROM vault_documents d
                     WHERE d.firm_id = rc.firm_id AND d.id = rc.source_id
                       AND (d.erased_at IS NOT NULL OR d.deleted_at IS NOT NULL)
                 )
             ) OR (
                 rc.source_type = 'publication'
                 AND EXISTS (
                     SELECT 1 FROM publications p
                     WHERE p.firm_id = rc.firm_id AND p.id = rc.source_id
                       AND p.content_purged_at IS NOT NULL
                 )
             ) OR (
                 rc.source_type = 'legal_case'
                 AND EXISTS (
                     SELECT 1 FROM legal_cases c
                     WHERE c.firm_id = rc.firm_id AND c.id = rc.source_id
                       AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff}
                       AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))
                 )
             ) OR (
                 rc.source_type = 'firm_memory'
                 AND EXISTS (
                     SELECT 1 FROM firm_memories fm, legal_cases c
                     WHERE fm.firm_id = rc.firm_id AND fm.id = rc.source_id
                       AND fm.firm_id = c.firm_id AND fm.legal_case_id = c.id
                       AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff}
                       AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))
                 )
             )"
    )
    .delete()
    .await
}

async fn delete_firm_memories(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
    db::query!(
        "DELETE FROM firm_memories fm
             USING legal_cases c
             WHERE fm.firm_id = c.firm_id AND fm.legal_case_id = c.id
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff}
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
    )
    .delete()
    .await
}
