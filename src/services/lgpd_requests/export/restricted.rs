//! What the copy leaves out because access to it is restricted (#519). The person is told that such records may exist,
//! never how many. The member who approves the request sees how many confidential ones there are. Sealed records are
//! in no count. Which confidential content may go out is an open legal question (#512).

use laravel::db;
use serde::Serialize;

/// Said in the file and in the ready answer, whether or not there is anything to leave out.
pub const RESTRICTED_RECORDS_NOTICE: &str = "Podem existir registros sob acesso restrito que não foram incluídos \
     nesta cópia. O escritório responde sobre eles diretamente.";

#[derive(Debug, Serialize)]
pub struct RestrictedCount {
    pub kind: &'static str,
    pub label: &'static str,
    pub count: i64,
}

const KINDS: [(&str, &str); 7] = [
    ("cases", "Processos"),
    ("vault_documents", "Documentos do Cofre"),
    ("document_generations", "Minutas geradas"),
    ("obligations", "Vencimentos e obrigações"),
    ("process_movements", "Andamentos monitorados"),
    ("watchlist_hits", "Publicações monitoradas"),
    ("case_act_explanations", "Explicações de atos"),
];

/// Confidential records of the contact that the export filters leave out, one entry per kind that has any.
pub async fn restricted_counts(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<RestrictedCount>> {
    let mut found = case_counts(firm_id, contact_id).await?;
    found.extend(document_counts(firm_id, contact_id).await?);
    Ok(KINDS
        .iter()
        .filter_map(|&(kind, label)| {
            let count = found.iter().find(|(name, _)| name == kind)?.1;
            (count > 0).then_some(RestrictedCount { kind, label, count })
        })
        .collect())
}

/// Records that are confidential because their case is. Sealed cases, and all that hangs from them, are not counted. An
/// explanation the client reads in the portal is in the copy (`case_act_explanations::export_for_contact`), so not here.
async fn case_counts(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<(String, i64)>> {
    db::query!(
        "WITH hidden AS (
            SELECT id, contact_id, portal_enabled FROM legal_cases
            WHERE firm_id = {firm_id} AND confidentiality_level = 'confidencial'
              AND is_sealed = FALSE AND strict_seal = FALSE
         )
         SELECT 'cases' AS kind, COUNT(*) AS total FROM hidden WHERE contact_id = {contact_id}
         UNION ALL
         SELECT 'document_generations', COUNT(*) FROM document_generations g
         JOIN hidden ON hidden.id = g.legal_case_id
         WHERE g.firm_id = {firm_id} AND g.contact_id = {contact_id}
         UNION ALL
         SELECT 'process_movements', COUNT(*) FROM process_movements m
         JOIN process_monitors pm ON pm.firm_id = m.firm_id AND pm.id = m.monitor_id
         JOIN hidden ON hidden.id = pm.legal_case_id
         WHERE m.firm_id = {firm_id} AND hidden.contact_id = {contact_id}
         UNION ALL
         SELECT 'watchlist_hits', COUNT(*) FROM publication_watchlist_hits h
         JOIN hidden ON hidden.id = h.legal_case_id
         WHERE h.firm_id = {firm_id} AND h.contact_id = {contact_id} AND h.status = 'linked'
         UNION ALL
         SELECT 'case_act_explanations', COUNT(*) FROM case_act_explanations e
         JOIN hidden ON hidden.id = e.legal_case_id
         WHERE e.firm_id = {firm_id} AND e.contact_id = {contact_id}
           AND e.status IN ('approved', 'sent') AND e.approved_text_encrypted IS NOT NULL
           AND NOT (e.portal_visible AND hidden.portal_enabled AND hidden.contact_id = e.contact_id)"
    )
    .select_as::<(String, i64)>()
    .await
}

/// Vault documents and obligations, which can be confidential by their case or by the document itself.
async fn document_counts(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<(String, i64)>> {
    db::query!(
        "SELECT 'vault_documents' AS kind, COUNT(*) AS total FROM vault_documents d
         LEFT JOIN legal_cases lc ON lc.firm_id = d.firm_id AND lc.id = d.legal_case_id
         WHERE d.firm_id = {firm_id} AND d.contact_id = {contact_id}
           AND d.erased_at IS NULL AND d.deleted_at IS NULL AND d.confidentiality_level <> 'sigiloso'
           AND (d.legal_case_id IS NULL OR (lc.is_sealed = FALSE AND lc.strict_seal = FALSE
                AND lc.confidentiality_level <> 'sigiloso'))
           AND (d.confidentiality_level = 'confidencial' OR lc.confidentiality_level = 'confidencial')
         UNION ALL
         SELECT 'obligations', COUNT(*) FROM document_obligations o
         LEFT JOIN legal_cases lc ON lc.firm_id = o.firm_id AND lc.id = o.legal_case_id
         LEFT JOIN vault_documents vd ON vd.firm_id = o.firm_id AND vd.id = o.vault_document_id
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id}
           AND (o.legal_case_id IS NULL OR (lc.is_sealed = FALSE AND lc.strict_seal = FALSE
                AND lc.confidentiality_level <> 'sigiloso'))
           AND (o.vault_document_id IS NULL OR vd.confidentiality_level <> 'sigiloso')
           AND (lc.confidentiality_level = 'confidencial' OR vd.confidentiality_level = 'confidencial')"
    )
    .select_as::<(String, i64)>()
    .await
}
