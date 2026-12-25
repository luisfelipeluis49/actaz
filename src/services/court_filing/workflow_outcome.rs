//! How a filing attempt ended (#212, #457).

use crate::models::{FilingAttempt, FilingPackage};
use crate::services::court_filing::workflow_unsaved::UnsavedAnswer;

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
        /// The number of this late answer when it is not the one on the package.
        other_protocol: Option<String>,
    },
    Failed {
        package: FilingPackage,
        attempt: FilingAttempt,
        error_code: String,
    },
    /// The attempt ended and the database refused to record it (#457). An outcome and not an error: the framework
    /// replaces the text of an error page, and the lawyer must see what the court answered.
    AnswerNotSaved(UnsavedAnswer),
    /// The sending task ended without an answer, so nobody knows whether the court received the petition.
    Interrupted,
}
