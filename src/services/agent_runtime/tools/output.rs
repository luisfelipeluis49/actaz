//! What a tool answers: the JSON for the model, the sources behind it and the records it touched.

use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCitation {
    pub ref_key: String,
    pub kind: String,
    pub id: i64,
    pub label: String,
    pub href: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieved_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validity_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validity_checked_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validity_warning: Option<String>,
}

impl ToolCitation {
    /// Builds a citation pointing to an internal ERP record without external provenance metadata.
    pub fn internal(ref_key: String, kind: impl Into<String>, id: i64, label: String, href: String) -> Self {
        Self {
            ref_key,
            kind: kind.into(),
            id,
            label,
            href,
            source_url: None,
            retrieved_at: None,
            validity_status: None,
            validity_checked_at: None,
            validity_warning: None,
        }
    }
}

pub struct ToolExecutionOutput {
    pub outcome: &'static str,
    pub result: Value,
    pub citations: Vec<ToolCitation>,
    pub touched_case_ids: Vec<i64>,
    pub touched_sources: Vec<(String, i64, Option<i64>)>,
}

impl ToolExecutionOutput {
    /// Output with no citations and no touched cases or sources.
    pub(super) fn bare(outcome: &'static str, result: Value) -> Self {
        Self {
            outcome,
            result,
            citations: Vec::new(),
            touched_case_ids: Vec::new(),
            touched_sources: Vec::new(),
        }
    }

    /// Successful output with its sources; it touched no case.
    pub(super) fn cited(result: Value, citations: Vec<ToolCitation>) -> Self {
        Self {
            citations,
            ..Self::bare("ok", result)
        }
    }

    /// Successful output that touched exactly one case.
    pub(super) fn for_case(result: Value, citations: Vec<ToolCitation>, case_id: i64) -> Self {
        Self {
            touched_case_ids: vec![case_id],
            ..Self::cited(result, citations)
        }
    }
}

pub(super) fn denied_output(message: &str) -> ToolExecutionOutput {
    ToolExecutionOutput::bare("denied", json!({ "error": message }))
}

pub(super) fn error_output(message: &str) -> ToolExecutionOutput {
    ToolExecutionOutput::bare("error", json!({ "error": message }))
}

pub(super) fn not_found_output(message: &str) -> ToolExecutionOutput {
    ToolExecutionOutput::bare("not_found", json!({ "error": message }))
}
