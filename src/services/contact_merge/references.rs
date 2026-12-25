//! Every column of the database that points at a contact, and what a merge does with it (#519).

/// What happens to the rows of the contact that goes away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Treatment {
    /// They belong to the remaining contact afterwards.
    Moved,
    /// The remaining contact's own row wins; the source's is moved only when there is none.
    MovedIfAbsent,
    /// The merge is refused while there are any (`ensure_no_financial_blockers`).
    Blocks,
    /// They end with the contact: a sign-in must not survive in another person's name.
    Deleted,
    /// Derived from the contact and computed again.
    Recomputed,
}

use Treatment::{Blocks, Deleted, Moved, MovedIfAbsent, Recomputed};

/// `(table, column, treatment)`. `tests/crm_dedupe/references.rs` compares it with the schema: a new table with a
/// contact reference fails there until the merge handles it and it is listed here.
pub const CONTACT_REFERENCES: &[(&str, &str, Treatment)] = &[
    ("agent_runs", "contact_id", Moved),
    ("agent_sessions", "contact_id", Moved),
    ("case_act_explanations", "contact_id", Moved),
    ("case_fee_agreements", "client_contact_id", Blocks),
    ("case_fee_events", "client_contact_id", Blocks),
    ("case_fee_events", "opposing_contact_id", Blocks),
    ("case_fee_instalments", "client_contact_id", Blocks),
    ("case_fee_reciprocal_obligations", "client_contact_id", Blocks),
    ("channel_capture_entries", "contact_id", Moved),
    ("client_fund_bank_details", "contact_id", MovedIfAbsent),
    ("client_fund_receipts", "contact_id", Moved),
    ("client_fund_statements", "contact_id", Moved),
    ("collection_outbox", "contact_id", Moved),
    ("contact_consents", "contact_id", Moved),
    ("contact_interactions", "contact_id", Moved),
    ("contact_match_keys", "contact_id", Recomputed),
    ("data_subject_requests", "contact_id", Moved),
    ("document_generations", "contact_id", Moved),
    ("document_obligations", "contact_id", Moved),
    ("document_requirements", "contact_id", Moved),
    ("domicilio_clients", "contact_id", Moved),
    ("fee_retention_authorizations", "contact_id", Moved),
    ("finance_charges", "contact_id", Moved),
    ("finance_contact_documents", "contact_id", MovedIfAbsent),
    ("finance_entry_links", "contact_id", Moved),
    ("finance_title_links", "contact_id", Moved),
    ("follow_ups", "contact_id", Moved),
    ("intake_checklists", "contact_id", Moved),
    ("invoices", "client_contact_id", Blocks),
    ("legal_cases", "contact_id", Moved),
    ("mail_outbox", "contact_id", Moved),
    ("opportunities", "contact_id", Moved),
    ("portal_accesses", "contact_id", MovedIfAbsent),
    ("portal_audit_logs", "contact_id", Moved),
    ("portal_document_releases", "contact_id", Deleted),
    ("portal_login_tokens", "contact_id", Deleted),
    ("portal_sessions", "contact_id", Deleted),
    ("publication_watchlist_hits", "contact_id", Moved),
    ("publication_watchlists", "contact_id", Moved),
    ("signature_signers", "contact_id", Moved),
    ("vault_documents", "contact_id", Moved),
    ("whatsapp_messages", "contact_id", Moved),
    ("whatsapp_threads", "contact_id", Moved),
];
