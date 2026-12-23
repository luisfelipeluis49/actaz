//! How a filing attempt ended (#212, #457).

use crate::models::{FilingAttempt, FilingPackage};

pub enum SubmitOutcome {
    Filed {
        package: FilingPackage,
        attempt: FilingAttempt,
        filing_proof_id: Option<i64>,
        receipt_vault_document_id: Option<i64>,
        manifest_drifted: bool,
    },
    HandoffRequired {
        package: FilingPackage,
        attempt: FilingAttempt,
        error_code: String,
        secondary_protocol: Option<String>,
        court_message: Option<String>,
    },
    AlreadyFiledLateReply {
        package: FilingPackage,
        attempt: FilingAttempt,
        error_code: String,
        matches_existing: bool,
    },
    Failed {
        package: FilingPackage,
        attempt: FilingAttempt,
        error_code: String,
    },
    /// The court answered with this number and the database refused it twice (#457). An outcome and not
    /// an error: the framework replaces the text of an error page, and the lawyer must see the number.
    ProtocolNotSaved { protocol_number: String },
    /// The sending task ended without an answer, so nobody knows whether the court received the petition.
    Interrupted,
}
