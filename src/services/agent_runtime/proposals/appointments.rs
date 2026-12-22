use laravel::validation::Validate;

use super::*;
use crate::http::handlers::agenda::appointments::{self, AppointmentForm};
use crate::models::AppointmentPolicy;

/// An appointment for the person who approves it: one São Paulo day and two times of it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreateAppointmentProposalPayload {
    pub title: String,
    /// `crm`, `law` or `adm`: the agenda it shows up in.
    pub area: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// `HH:MM`.
    pub start_time: String,
    pub end_time: String,
    pub location: Option<String>,
    pub description: Option<String>,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub contact_name: Option<String>,
}

impl CreateAppointmentProposalPayload {
    /// The agenda's own form, after every rule it has. `user` becomes responsible for the appointment.
    pub async fn checked_form(&self, user: &User, firm_id: i64) -> laravel::Result<AppointmentForm> {
        let form = AppointmentForm {
            title: self.title.clone(),
            area: self.area.clone(),
            starts_at: format!("{}T{}", self.date, self.start_time),
            ends_at: format!("{}T{}", self.date, self.end_time),
            all_day: false,
            location: self.location.clone(),
            responsible_user_id: Some(user.id),
            legal_case_id: self.legal_case_id,
            notes: self.notes(),
        };
        form.validate().await?;
        appointments::check_new(user, firm_id, &form).await?;
        Ok(form)
    }

    /// Appointments have no contact of their own, so the notes point to the contact's page. They hold its number only:
    /// erasing the contact then leaves nothing personal behind here.
    fn notes(&self) -> Option<String> {
        let contact = self
            .contact_id
            .map(|id| format!("Contato nº {id} do CRM: /erp/crm/contacts/{id}"));
        let notes: Vec<String> = self.description.iter().cloned().chain(contact).collect();
        (!notes.is_empty()).then(|| notes.join("\n\n"))
    }
}

pub(super) async fn approve_create_appointment(
    user: &User,
    firm_id: i64,
    proposal: &AgentProposal,
) -> laravel::Result<ProposalDecisionOutcome> {
    user.authorize(AppointmentPolicy::create, firm_id).await?;
    let payload: CreateAppointmentProposalPayload = parse_payload(proposal)?;
    if let Some(case_id) = payload.legal_case_id {
        ensure_open_case(user, firm_id, case_id).await?;
    }
    if let Some(contact_id) = payload.contact_id {
        ensure_active_contact(user, firm_id, contact_id).await?;
    }
    let form = payload.checked_form(user, firm_id).await?;

    let approval = approval_for(user, firm_id, proposal);
    db::transaction(async |tx| {
        let create = async { Ok(appointments::create_for(user, firm_id, form).await?.id) };
        commit_approval(tx, &approval, (PROPOSAL_KIND_CREATE_APPOINTMENT, "appointment"), create).await
    })
    .await
}
