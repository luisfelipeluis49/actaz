use laravel::db;
use laravel::time::civil;

use super::{
    DOMICILIO_ADMIN_PREFIX, FINAL_STATUSES, PurgeReport, REVEAL_ACTION, cutoff, pending_vault_proofs, with_erasure,
};

pub(super) async fn purge_scope(today: civil::Date, case: Option<(i64, i64)>) -> laravel::Result<PurgeReport> {
    let cutoff = cutoff(today);
    let firm_id = case.map(|(firm, _)| firm);
    let case_id = case.map(|(_, id)| id);
    let finals = FINAL_STATUSES;

    for (proof_firm_id, proof_id) in pending_vault_proofs(cutoff, case).await? {
        crate::console::vault::migrate_one(proof_firm_id, proof_id).await?;
    }

    let (report, vault_objects) = with_erasure(async || {
        // Publications of finally archived cases: the revisions go, the row is scrubbed (deadlines and reviews keep
        // their link). `sealed_content` holds the sealed text, payload, CNJ number, link and hash.
        // Expiration and obligation alerts (#68, ADR 0067): obligations of finally archived cases go with the case; their
        // history and alert claims cascade.
        db::query!(
            "DELETE FROM document_obligations o USING legal_cases c \
             WHERE o.legal_case_id = c.id AND o.firm_id = c.firm_id \
             AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
             AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .delete()
        .await?;
        // Process monitoring (#70, ADR 0073): the monitor and its movements (cascade) go with the finally archived case.
        db::query!(
            "DELETE FROM process_monitors m USING legal_cases c \
             WHERE m.legal_case_id = c.id AND m.firm_id = c.firm_id \
             AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
             AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .delete()
        .await?;
        let revisions_deleted = db::query!(
            "DELETE FROM publication_revisions r USING publications p, legal_cases c \
             WHERE r.publication_id = p.id AND p.legal_case_id = c.id AND p.firm_id = c.firm_id \
             AND p.content_purged_at IS NULL \
             AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
             AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .delete()
        .await?;
        let publications_scrubbed = db::query!(
            "UPDATE publications p SET raw_text = '', raw_payload = jsonb_build_object(), sealed_content = NULL, \
             source_url = NULL, content_purged_at = now() AT TIME ZONE 'UTC', updated_at = now() AT TIME ZONE 'UTC' \
             FROM legal_cases c \
             WHERE p.legal_case_id = c.id AND p.firm_id = c.firm_id AND p.content_purged_at IS NULL \
             AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
             AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;

        // Credential reveals: 5 years after each one. Firm-wide, so not part of a single case's erasure.
        let reveal_logs_deleted = if case_id.is_none() {
            let action = REVEAL_ACTION;
            db::query!(
                "DELETE FROM activity_log WHERE action = {action} \
                 AND (created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < {cutoff}"
            )
            .delete()
            .await?
        } else {
            0
        };

        // Sealed-case views: 5 years after the view or after the final archiving, whichever is later. A view of a
        // case that no longer exists only waits for its own date. The trigger re-checks the same rule.
        let views_deleted = db::query!(
            "DELETE FROM sealed_case_views v \
             WHERE (v.viewed_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < {cutoff} \
             AND ({case_id}::bigint IS NULL OR (v.legal_case_id = {case_id} AND v.firm_id = {firm_id})) \
             AND NOT EXISTS (SELECT 1 FROM legal_cases c WHERE c.id = v.legal_case_id \
                 AND NOT (c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff}))"
        )
        .delete()
        .await?;

        // Confidential access logs (#74): 5 years after access or after linked case's final archiving, whichever is later.
        let _confidential_access_logs_deleted = db::query!(
            "DELETE FROM confidential_access_logs l \
             WHERE (l.accessed_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < {cutoff} \
             AND ({case_id}::bigint IS NULL OR (l.legal_case_id = {case_id} AND l.firm_id = {firm_id})) \
             AND (l.legal_case_id IS NULL OR NOT EXISTS (SELECT 1 FROM legal_cases c WHERE c.id = l.legal_case_id \
                 AND NOT (c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff})))"
        )
        .delete()
        .await?;

        // Domicílio (#82, J6): communications of finally archived cases, and communications with no case whose
        // client contract ended, 5 years on. Their opening log goes with them (the trigger allows it here).
        let domicilio_openings_deleted = db::query!(
            "DELETE FROM domicilio_openings o USING domicilio_communications m \
             WHERE o.domicilio_communication_id = m.id AND o.firm_id = m.firm_id \
             AND ((m.legal_case_id IS NOT NULL AND EXISTS (SELECT 1 FROM legal_cases c WHERE c.id = m.legal_case_id \
                    AND c.firm_id = m.firm_id AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL \
                    AND c.closed_on < {cutoff})) \
                  OR (m.legal_case_id IS NULL AND {case_id}::bigint IS NULL AND EXISTS (SELECT 1 FROM domicilio_clients k \
                    WHERE k.id = m.domicilio_client_id AND k.contract_ended_on IS NOT NULL \
                    AND k.contract_ended_on < {cutoff}))) \
             AND ({case_id}::bigint IS NULL OR (m.legal_case_id = {case_id} AND m.firm_id = {firm_id}))"
        )
        .delete()
        .await?;
        let domicilio_communications_deleted = db::query!(
            "DELETE FROM domicilio_communications m \
             WHERE ((m.legal_case_id IS NOT NULL AND EXISTS (SELECT 1 FROM legal_cases c WHERE c.id = m.legal_case_id \
                    AND c.firm_id = m.firm_id AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL \
                    AND c.closed_on < {cutoff})) \
                  OR (m.legal_case_id IS NULL AND {case_id}::bigint IS NULL AND EXISTS (SELECT 1 FROM domicilio_clients k \
                    WHERE k.id = m.domicilio_client_id AND k.contract_ended_on IS NOT NULL \
                    AND k.contract_ended_on < {cutoff}))) \
             AND ({case_id}::bigint IS NULL OR (m.legal_case_id = {case_id} AND m.firm_id = {firm_id}))"
        )
        .delete()
        .await?;
        let domicilio_admin_logs_deleted = if case_id.is_none() {
            let pattern = format!("{DOMICILIO_ADMIN_PREFIX}%");
            db::query!(
                "DELETE FROM activity_log WHERE action LIKE {pattern} \
                 AND (created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < {cutoff}"
            )
            .delete()
            .await?
        } else {
            0
        };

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
        .await?;

        // The proof tombstone and Vault unlink commit together. A pending legacy cleanup keeps its link for a retry.
        let mut vault_objects = db::query!(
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
                    disk='vault',storage_path='erased/proofs/'||fp.firm_id::text||'/'||fp.id::text,
                    size=1,mime='application/pdf',
                    sha256='e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
                    is_encrypted=FALSE,source_cleanup_pending=FALSE,source_cleanup_disk=NULL,source_cleanup_path=NULL,
                    updated_at=now()
                FROM eligible e WHERE e.firm_id=fp.firm_id AND e.source_filing_proof_id=fp.id
                  AND fp.erased_at IS NULL
                RETURNING fp.firm_id,fp.id
             )
             UPDATE vault_documents d SET title_encrypted='',kind='other',legal_case_id=NULL,contact_id=NULL,
                uploaded_by_id=NULL,retention_obligation=FALSE,
                lifecycle_state='descartado',
                digitized_by_name_encrypted=NULL,digitization_process_encrypted=NULL,legal_hold_reason_encrypted=NULL,
                storage_path='erased/'||d.firm_id::text||'/'||d.id::text,
                data_key_encrypted='',mime_type='application/pdf',size_bytes=1,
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
        .await?;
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
        .await?;
        let erased_doc_count = vault_objects.len() as u64;
        vault_objects.extend(version_objects);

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
        .await?;
        db::query!(
            "DELETE FROM firm_memories fm
             USING legal_cases c
             WHERE fm.firm_id = c.firm_id AND fm.legal_case_id = c.id
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff}
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .delete()
        .await?;

        // Agent runtime (#52, #54, ADR 0048, ADR 0051): scrub encrypted payloads for erased cases
        // (both directly linked and touched via `agent_tool_call_cases`, including
        // `agent_tool_calls.result_encrypted` via `actaz.erasure`) while keeping metadata intact.
        let scrubbed_agent_payload = laravel::crypt::encrypt_string("[eliminado]")?;
        db::query!(
            "UPDATE agent_tool_calls tc SET result_encrypted = NULL \
             FROM agent_runs r, legal_cases c \
             WHERE tc.run_id = r.id AND tc.firm_id = r.firm_id \
               AND r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE agent_plan_revisions pr SET before_plan_encrypted = NULL, after_plan_encrypted = {scrubbed_agent_payload} \
             FROM agent_runs r, legal_cases c \
             WHERE pr.run_id = r.id AND pr.firm_id = r.firm_id AND r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               ) OR EXISTS ( \
                   SELECT 1 FROM agent_proposals p \
                   WHERE p.firm_id = r.firm_id AND p.run_id = r.id AND p.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE agent_proposals p SET title_encrypted = {scrubbed_agent_payload}, payload_encrypted = {scrubbed_agent_payload}, \
             updated_at = now() AT TIME ZONE 'UTC' \
             FROM agent_runs r, legal_cases c \
             WHERE p.run_id = r.id AND p.firm_id = r.firm_id AND p.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR p.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;
        db::query!(
            "DELETE FROM agent_run_attachments a \
             USING agent_runs r, legal_cases c \
             WHERE a.run_id = r.id AND a.firm_id = r.firm_id \
               AND r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               ) OR EXISTS ( \
                   SELECT 1 FROM agent_proposals p \
                   WHERE p.firm_id = r.firm_id AND p.run_id = r.id AND p.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .delete()
        .await?;
        db::query!(
            "UPDATE agent_messages m SET content_encrypted = {scrubbed_agent_payload}, attachments_json = NULL \
             FROM agent_runs r, legal_cases c \
             WHERE m.run_id = r.id AND m.firm_id = r.firm_id \
               AND r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE agent_subtasks st SET objective_encrypted = {scrubbed_agent_payload}, output_encrypted = NULL, \
             updated_at = now() AT TIME ZONE 'UTC' \
             FROM agent_runs r, legal_cases c \
             WHERE st.run_id = r.id AND st.firm_id = r.firm_id \
               AND r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE agent_runs r SET prompt_encrypted = {scrubbed_agent_payload}, plan_json_encrypted = NULL, \
             answer_encrypted = NULL, citations_json_encrypted = NULL, updated_at = now() AT TIME ZONE 'UTC' \
             FROM legal_cases c \
             WHERE r.firm_id = c.firm_id \
               AND (r.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_tool_call_cases tcc \
                   WHERE tcc.firm_id = r.firm_id AND tcc.run_id = r.id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE agent_sessions s SET title_encrypted = {scrubbed_agent_payload}, \
             updated_at = now() AT TIME ZONE 'UTC' \
             FROM legal_cases c \
             WHERE s.firm_id = c.firm_id \
               AND (s.legal_case_id = c.id OR EXISTS ( \
                   SELECT 1 FROM agent_runs r \
                   JOIN agent_tool_call_cases tcc ON tcc.firm_id = r.firm_id AND tcc.run_id = r.id \
                   WHERE r.session_id = s.id AND r.firm_id = s.firm_id AND tcc.legal_case_id = c.id \
               )) \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;

        // Document validation (#60, ADR 0054): scrub encrypted labels, notes, findings, and dates on case erasure.
        let scrubbed_doc_issues = laravel::crypt::encrypt_string("[eliminado]")?;
        let scrubbed_doc_issues_json = laravel::crypt::encrypt_string("[\"[eliminado]\"]")?;
        db::query!(
            "UPDATE document_validation_results r \
             SET issues_json_encrypted = {scrubbed_doc_issues_json}, \
                 summary_encrypted = CASE WHEN r.summary_encrypted IS NOT NULL THEN {scrubbed_doc_issues} ELSE NULL END, \
                 detected_issue_date = NULL, \
                 detected_expiry_date = NULL \
             FROM document_requirements req, legal_cases c \
             WHERE r.firm_id = req.firm_id \
               AND r.requirement_id = req.id \
               AND req.firm_id = c.firm_id \
               AND req.legal_case_id = c.id \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE document_requirements req \
             SET label_encrypted = {scrubbed_doc_issues}, \
                 review_notes_encrypted = CASE WHEN req.review_notes_encrypted IS NOT NULL THEN {scrubbed_doc_issues} ELSE NULL END, \
                 updated_at = now() AT TIME ZONE 'UTC' \
             FROM legal_cases c \
             WHERE req.firm_id = c.firm_id \
               AND req.legal_case_id = c.id \
               AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
               AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
        )
        .update()
        .await?;

        // Electronic signatures (#67): signer names and e-mails are scrubbed 5 years after the request reached a terminal
        // state (`signature_requests.closed_at`, set by a trigger). Firm-wide, so not part of a single case's erasure.
        let signers_scrubbed = if case_id.is_none() {
            let scrubbed_signer = laravel::crypt::encrypt_string("[removido]")?;
            db::query!(
                "UPDATE signature_signers s SET name_encrypted = {scrubbed_signer}, email_encrypted = {scrubbed_signer}, \
                 contact_id = NULL, pii_scrubbed_at = now() \
                 FROM signature_requests r \
                 WHERE r.firm_id = s.firm_id AND r.id = s.request_id AND s.pii_scrubbed_at IS NULL \
                 AND r.closed_at IS NOT NULL \
                 AND (r.closed_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < {cutoff}"
            )
            .update()
            .await?
        } else {
            0
        };

        Ok((
            PurgeReport {
                publications_scrubbed,
                revisions_deleted,
                reveal_logs_deleted,
                views_deleted,
                domicilio_communications_deleted,
                domicilio_openings_deleted,
                domicilio_admin_logs_deleted,
                vault_documents_erased: erased_doc_count,
                signers_scrubbed,
            },
            vault_objects,
        ))
    })
    .await?;

    for (disk_name, path) in vault_objects {
        if let Ok(disk) = laravel::storage::disk(&disk_name) {
            // If an object store is unavailable, the object is no longer referenced and the orphan sweep retries it.
            let _ = disk.delete(&path).await;
        }
    }
    Ok(report)
}
