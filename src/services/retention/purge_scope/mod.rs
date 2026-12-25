use laravel::db;
use laravel::time::civil;

use super::{
    DOMICILIO_ADMIN_PREFIX, FINAL_STATUSES, PurgeReport, REVEAL_ACTION, cutoff, pending_vault_proofs, with_erasure,
};

mod agents;
mod vault;

/// The cut-off date and the optional `(firm_id, case_id)` a purge is limited to; the queries read them by name.
#[derive(Clone, Copy)]
struct Scope {
    today: civil::Date,
    cutoff: civil::Date,
    firm_id: Option<i64>,
    case_id: Option<i64>,
    finals: &'static [&'static str],
}

impl Scope {
    /// `(today, cutoff, case_id, firm_id, finals)`, the names the SQL below interpolates.
    fn parts(
        &self,
    ) -> (
        civil::Date,
        civil::Date,
        Option<i64>,
        Option<i64>,
        &'static [&'static str],
    ) {
        (self.today, self.cutoff, self.case_id, self.firm_id, self.finals)
    }
}

pub(super) async fn purge_scope(today: civil::Date, case: Option<(i64, i64)>) -> laravel::Result<PurgeReport> {
    let scope = Scope {
        today,
        cutoff: cutoff(today),
        firm_id: case.map(|(firm, _)| firm),
        case_id: case.map(|(_, id)| id),
        finals: FINAL_STATUSES,
    };
    for (proof_firm_id, proof_id) in pending_vault_proofs(scope.cutoff, case).await? {
        crate::services::filing_proofs::migration::migrate_one(proof_firm_id, proof_id).await?;
    }
    let (report, vault_objects) = with_erasure(async || erase_in_transaction(&scope).await).await?;
    for (disk_name, path) in vault_objects {
        if let Ok(disk) = laravel::storage::disk(&disk_name) {
            // If an object store is unavailable, the object is no longer referenced and the orphan sweep retries it.
            let _ = disk.delete(&path).await;
        }
    }
    Ok(report)
}

async fn erase_in_transaction(s: &Scope) -> laravel::Result<(PurgeReport, Vec<(String, String)>)> {
    purge_alert_records(s).await?;
    let (revisions_deleted, publications_scrubbed) = scrub_publications(s).await?;
    let reveal_logs_deleted = purge_reveal_logs(s).await?;
    let views_deleted = purge_access_logs(s).await?;
    let (domicilio_openings_deleted, domicilio_communications_deleted) = purge_domicilio(s).await?;
    let domicilio_admin_logs_deleted = purge_domicilio_admin_logs(s).await?;
    let (vault_objects, vault_documents_erased) = vault::erase(s).await?;
    agents::scrub(s).await?;
    let signers_scrubbed = scrub_signers(s).await?;
    let report = PurgeReport {
        publications_scrubbed,
        revisions_deleted,
        reveal_logs_deleted,
        views_deleted,
        domicilio_communications_deleted,
        domicilio_openings_deleted,
        domicilio_admin_logs_deleted,
        vault_documents_erased,
        signers_scrubbed,
        watchlist_hits_purged: 0,
        consent_origins_erased: 0,
    };
    Ok((report, vault_objects))
}

async fn purge_alert_records(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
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
    scrub_deadline_reasons(s).await?;
    purge_filing_packages(s).await
}

/// Why the dates of a deadline changed (#519, ADR 0097): the free text goes, the dates and who changed them stay.
async fn scrub_deadline_reasons(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
    db::query!(
        "UPDATE deadline_changes ch SET reason_encrypted = NULL FROM deadlines d, legal_cases c \
             WHERE ch.deadline_id = d.id AND ch.firm_id = d.firm_id AND d.legal_case_id = c.id AND d.firm_id = c.firm_id \
             AND ch.reason_encrypted IS NOT NULL \
             AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
             AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
    )
    .update()
    .await
}

/// Assisted court-filing packages (#212, ADR 0079): packages, attachments and attempts (cascade) go with the case.
async fn purge_filing_packages(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
    db::query!(
        "DELETE FROM filing_packages fp USING legal_cases c \
             WHERE fp.legal_case_id = c.id AND fp.firm_id = c.firm_id \
             AND c.status IN ({...finals}) AND c.closed_on IS NOT NULL AND c.closed_on < {cutoff} \
             AND ({case_id}::bigint IS NULL OR (c.id = {case_id} AND c.firm_id = {firm_id}))"
    )
    .delete()
    .await
}

async fn scrub_publications(s: &Scope) -> laravel::Result<(u64, u64)> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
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
    Ok((revisions_deleted, publications_scrubbed))
}

async fn purge_reveal_logs(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, _, _) = s.parts();
    // Credential reveals: 5 years after each one. Firm-wide, so not part of a single case's erasure.
    if case_id.is_some() {
        return Ok(0);
    }
    let action = REVEAL_ACTION;
    db::query!(
        "DELETE FROM activity_log WHERE action = {action} \
                 AND (created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < {cutoff}"
    )
    .delete()
    .await
}

async fn purge_access_logs(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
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
    Ok(views_deleted)
}

async fn purge_domicilio(s: &Scope) -> laravel::Result<(u64, u64)> {
    let (_, cutoff, case_id, firm_id, finals) = s.parts();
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
    Ok((domicilio_openings_deleted, domicilio_communications_deleted))
}

async fn purge_domicilio_admin_logs(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, _, _) = s.parts();
    if case_id.is_some() {
        return Ok(0);
    }
    let pattern = format!("{DOMICILIO_ADMIN_PREFIX}%");
    db::query!(
        "DELETE FROM activity_log WHERE action LIKE {pattern} \
                 AND (created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < {cutoff}"
    )
    .delete()
    .await
}

async fn scrub_signers(s: &Scope) -> laravel::Result<u64> {
    let (_, cutoff, case_id, _, _) = s.parts();
    // Electronic signatures (#67): signer names and e-mails are scrubbed 5 years after the request reached a terminal
    // state (`signature_requests.closed_at`, set by a trigger). Firm-wide, so not part of a single case's erasure.
    if case_id.is_some() {
        return Ok(0);
    }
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
    .await
}
