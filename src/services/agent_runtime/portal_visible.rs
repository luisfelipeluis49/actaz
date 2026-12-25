//! What the WhatsApp assistant is told about a client's cases: plain data, filled only by `case_context`.

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PortalVisibleMovement {
    pub id: i64,
    pub availability_date: String,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PortalVisibleDeadline {
    pub id: i64,
    pub title: String,
    pub kind: String,
    pub soft_deadline: Option<String>,
    pub fatal_deadline: String,
    pub completed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PortalVisibleDocumentRequest {
    pub id: i64,
    pub label: String,
    pub expected_kind_label: String,
    pub instruction: Option<String>,
    pub due_on: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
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
