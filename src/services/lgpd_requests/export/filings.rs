//! Petitions of the client's own cases that reached a court, or whose doubtful send was discarded (#457).

use std::fmt::Write as _;

use laravel::db::{self, FromRow};
use serde::Serialize;

use crate::models::filing_package::{petition_kind_label, status_label};
use crate::support::lenient_encrypted::LenientEncrypted;

#[derive(Serialize)]
pub struct ExportedCourtFiling {
    pub id: i64,
    pub legal_case_id: i64,
    pub court_code: String,
    pub petition_kind: String,
    pub status: String,
    pub filed_at: Option<i64>,
    pub protocol_number: Option<String>,
    /// When somebody checked at the court that a doubtful send did not arrive, and what they wrote.
    pub court_checked_at: Option<i64>,
    pub discard_reason: Option<String>,
}

#[derive(FromRow)]
struct CourtFilingRow {
    id: i64,
    legal_case_id: i64,
    court_code: String,
    petition_kind: String,
    status: String,
    filed_at: Option<i64>,
    protocol_number_encrypted: LenientEncrypted<String>,
    court_checked_at: Option<i64>,
    court_check_reason_encrypted: LenientEncrypted<String>,
}

/// Never a draft, a title, a note or a certificate, and never a sealed or confidential case.
///
/// `TODO(legal)`: confirm that the reason a lawyer writes when discarding a doubtful send belongs in the
/// client's copy. The form tells the lawyer that it does (ADR 0079).
pub(super) async fn load_court_filings(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedCourtFiling>> {
    let rows = db::query!(
        "SELECT p.id, p.legal_case_id, p.court_code, p.petition_kind, p.status, p.protocol_number_encrypted,
                p.court_check_reason_encrypted,
                EXTRACT(EPOCH FROM p.filed_at)::bigint AS filed_at,
                EXTRACT(EPOCH FROM p.court_checked_at)::bigint AS court_checked_at
         FROM filing_packages p
         JOIN legal_cases lc ON lc.firm_id = p.firm_id AND lc.id = p.legal_case_id
         WHERE p.firm_id = {firm_id} AND lc.contact_id = {contact_id}
           AND lc.is_sealed = FALSE AND lc.confidentiality_level = 'normal'
           AND (p.status = 'filed' OR p.court_checked_at IS NOT NULL)
         ORDER BY p.id ASC"
    )
    .select_as::<CourtFilingRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| ExportedCourtFiling {
            id: row.id,
            legal_case_id: row.legal_case_id,
            court_code: row.court_code,
            petition_kind: row.petition_kind,
            // A number that nobody confirmed stays inside the firm.
            protocol_number: (row.status == "filed")
                .then(|| row.protocol_number_encrypted.exported("filing_packages", row.id))
                .flatten(),
            status: row.status,
            filed_at: row.filed_at,
            court_checked_at: row.court_checked_at,
            discard_reason: row.court_check_reason_encrypted.exported("filing_packages", row.id),
        })
        .collect())
}

pub(super) fn write_court_filings(out: &mut String, filings: &[ExportedCourtFiling]) {
    let _ = writeln!(out, "20. PETIÇÕES PROTOCOLADAS EM TRIBUNAIS: {}", filings.len());
    for filing in filings {
        let protocol = filing
            .protocol_number
            .as_deref()
            .map_or_else(String::new, |n| format!(" — protocolo: {n}"));
        let _ = writeln!(
            out,
            "- {} (tribunal {}) — status: {}{protocol}",
            petition_kind_label(&filing.petition_kind),
            filing.court_code,
            status_label(&filing.status)
        );
        if let Some(reason) = &filing.discard_reason {
            let _ = writeln!(out, "    Motivo do descarte de um envio incerto: {reason}");
        }
    }
}
