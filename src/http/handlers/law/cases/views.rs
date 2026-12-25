use super::*;

/// Case fields sent to pages, only for cases the user may see. Fee columns stay server-side.
#[derive(Serialize)]
pub(super) struct CaseView {
    pub(super) id: i64,
    pub(super) is_sealed: bool,
    pub(super) confidentiality_level: String,
    pub(super) case_type: String,
    pub(super) title: String,
    /// No key opens the text of the case (#519): the title says so, and the other fields of the text are empty.
    pub(super) has_unreadable_text: bool,
    pub(super) status: String,
    pub(super) case_number: Option<String>,
    pub(super) court: Option<String>,
    pub(super) court_unit: Option<String>,
    pub(super) district: Option<String>,
    pub(super) state: Option<String>,
    pub(super) instance: Option<String>,
    pub(super) phase: Option<String>,
    pub(super) practice_area: Option<String>,
    pub(super) client_polo: Option<String>,
    pub(super) subject: Option<String>,
    pub(super) opposing_party: Option<String>,
    pub(super) cause_value_cents: Option<i64>,
    pub(super) cause_value: Option<String>,
    pub(super) opened_on: Option<civil::Date>,
    pub(super) closed_on: Option<civil::Date>,
    pub(super) description: Option<String>,
    pub(super) contact_id: Option<i64>,
    pub(super) responsible_user_id: Option<i64>,
    /// Outcome (#71): the form posts back `revision` for the stale-tab check.
    pub(super) outcome: Option<String>,
    pub(super) outcome_at: Option<civil::Date>,
    pub(super) outcome_amount: Option<String>,
    pub(super) revision: i64,
    pub(super) created_at: Timestamp,
    pub(super) updated_at: Timestamp,
}

impl CaseView {
    /// For the edit form: the words about an unreadable text are nothing to edit and to save.
    pub(super) fn for_form(legal_case: LegalCase) -> Self {
        let mut view = Self::from(legal_case);
        if view.has_unreadable_text {
            view.title.clear();
        }
        view
    }
}

impl From<LegalCase> for CaseView {
    fn from(c: LegalCase) -> Self {
        let text = c.text();
        Self {
            has_unreadable_text: c.has_unreadable_text(),
            is_sealed: c.is_sealed,
            confidentiality_level: c.effective_confidentiality_level().to_string(),
            cause_value: c
                .cause_value_cents
                .map(|cents| Money::brl(cents).format_pt_br().trim_start_matches("R$ ").to_string()),
            id: c.id,
            case_type: c.case_type,
            title: text.title,
            status: c.status,
            case_number: text.case_number,
            court: c.court,
            court_unit: c.court_unit,
            district: c.district,
            state: c.state,
            instance: c.instance,
            phase: c.phase,
            practice_area: c.practice_area,
            client_polo: c.client_polo,
            subject: text.subject,
            opposing_party: text.opposing_party,
            cause_value_cents: c.cause_value_cents,
            opened_on: c.opened_on,
            closed_on: c.closed_on,
            description: text.description,
            contact_id: c.contact_id,
            responsible_user_id: c.responsible_user_id,
            outcome_amount: c
                .outcome_amount_cents
                .map(|cents| Money::brl(cents).format_pt_br().trim_start_matches("R$ ").to_string()),
            outcome: c.outcome,
            outcome_at: c.outcome_at,
            revision: c.revision,
            created_at: c.created_at,
            updated_at: c.updated_at,
        }
    }
}

#[derive(Serialize)]
pub(super) struct CaseRow {
    pub(super) id: i64,
    pub(super) title: String,
    pub(super) case_type: String,
    pub(super) case_number: Option<String>,
    pub(super) has_unreadable_text: bool,
    pub(super) subject: Option<String>,
    pub(super) is_sealed: bool,
    pub(super) confidentiality_level: String,
    pub(super) status: String,
    pub(super) practice_area: Option<String>,
    pub(super) client_polo: Option<String>,
    pub(super) court: Option<String>,
    pub(super) client_name: Option<String>,
    pub(super) responsible_name: Option<String>,
    pub(super) updated_at: Timestamp,
}

#[derive(db::FromRow, Serialize)]
pub(super) struct ClientSummary {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
}

#[derive(db::FromRow, Serialize)]
pub(super) struct PersonSummary {
    pub(super) id: i64,
    pub(super) name: String,
}

#[derive(Serialize)]
pub(super) struct CaseSuggestion {
    pub(super) contact_id: i64,
    pub(super) practice_area: Option<&'static str>,
}

#[derive(Serialize)]
pub(super) struct SelectOption {
    pub(super) value: String,
    pub(super) label: String,
}

#[derive(Serialize)]
pub(super) struct DeadlineRow {
    pub(super) id: i64,
    pub(super) title: String,
    pub(super) kind: String,
    pub(super) soft_deadline: civil::Date,
    pub(super) fatal_deadline: civil::Date,
    pub(super) completed_at: Option<Timestamp>,
    /// Cancelled after a publication review (#91).
    pub(super) cancelled_at: Option<Timestamp>,
    /// Pending publication review (#91): the source publication was cancelled or changed.
    pub(super) publication_review_id: Option<i64>,
    pub(super) portal_visible: bool,
    /// Its publication was moved and nobody checked it yet: the portal does not show it (#519).
    pub(super) portal_held: bool,
}

#[derive(Serialize)]
pub(super) struct TaskRow {
    pub(super) id: i64,
    pub(super) title: String,
    pub(super) status: String,
    pub(super) area: String,
    pub(super) due_on: Option<civil::Date>,
    pub(super) assignee_name: Option<String>,
}

#[derive(Serialize)]
pub(super) struct ActivityRow {
    pub(super) id: i64,
    pub(super) action: String,
    pub(super) user_name: Option<String>,
    /// Who was added, removed, made responsible or got work, and who had it before.
    pub(super) person_name: Option<String>,
    pub(super) previous_name: Option<String>,
    pub(super) metadata: serde_json::Value,
    pub(super) created_at: Timestamp,
}
