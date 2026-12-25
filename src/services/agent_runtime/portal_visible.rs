//! What the WhatsApp assistant is told about a client's cases: plain data, filled only by `case_context`.

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct PortalVisibleMovement {
    pub id: i64,
    pub availability_date: String,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PortalVisibleDeadline {
    pub id: i64,
    pub title: String,
    pub kind: String,
    pub soft_deadline: Option<String>,
    pub fatal_deadline: String,
    pub completed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PortalVisibleDocumentRequest {
    pub id: i64,
    pub label: String,
    pub expected_kind_label: String,
    pub instruction: Option<String>,
    pub due_on: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PortalVisibleCase {
    pub id: i64,
    pub title: String,
    pub case_number: Option<String>,
    pub status: String,
    pub court: Option<String>,
    pub portal_status_summary: Option<String>,
    pub movements: Vec<PortalVisibleMovement>,
    pub deadlines: Vec<PortalVisibleDeadline>,
    pub open_document_requests: Vec<PortalVisibleDocumentRequest>,
}

/// Which released cases of a contact WhatsApp may speak about at this moment.
#[derive(Default)]
pub struct WhatsappScope {
    pub told: Vec<i64>,
    /// The client can open a case in the portal that is not told on WhatsApp. Never which, nor how many.
    pub keeps_cases_apart: bool,
}
