use laravel::time::{Timestamp, civil};

use super::*;
use crate::models::deadline_workflow::FIRM_TIMEZONE;

/// Where the user finds the record an approved proposal created: the most specific ERP page that exists.
pub(super) struct RecordLinks {
    /// Agenda area and case of the created tasks.
    tasks: HashMap<i64, (String, Option<i64>)>,
    /// Agenda area and day (São Paulo) of the created appointments.
    appointments: HashMap<i64, (String, civil::Date)>,
    /// Contact of the created interactions.
    interactions: HashMap<i64, i64>,
}

impl RecordLinks {
    pub async fn load(firm_id: i64, proposals: &[AgentProposal]) -> laravel::Result<Self> {
        let ids = |record_type: &str| -> Vec<i64> {
            proposals
                .iter()
                .filter(|p| p.executed_record_type.as_deref() == Some(record_type))
                .filter_map(|p| p.executed_record_id)
                .collect()
        };
        Ok(Self {
            tasks: task_places(firm_id, ids("Task")).await?,
            appointments: appointment_places(firm_id, ids("appointment")).await?,
            interactions: interaction_contacts(firm_id, ids("contact_interaction")).await?,
        })
    }

    pub fn url(&self, proposal: &AgentProposal) -> Option<String> {
        let record_id = proposal.executed_record_id?;
        match proposal.executed_record_type.as_deref()? {
            "Task" => {
                let (area, case_id) = self.tasks.get(&record_id)?;
                let agenda = agenda_path(area)?;
                Some(case_id.map_or(agenda.to_string(), |id| format!("{agenda}?legal_case_id={id}")))
            }
            "appointment" => {
                let (area, day) = self.appointments.get(&record_id)?;
                Some(format!("{}?view=week&week={day}", agenda_path(area)?))
            }
            "contact_interaction" => {
                let contact_id = self.interactions.get(&record_id)?;
                Some(format!("/erp/crm/contacts/{contact_id}"))
            }
            "VaultDocument" => Some("/erp/juridico/documentos".to_string()),
            "FirmMemory" => Some("/erp/juridico/memoria".to_string()),
            "time_entry" => Some("/erp/horas".to_string()),
            _ => None,
        }
    }
}

fn agenda_path(area: &str) -> Option<&'static str> {
    match area {
        "crm" => Some("/erp/crm/agenda"),
        "law" => Some("/erp/juridico/agenda"),
        "adm" => Some("/erp/adm/agenda"),
        _ => None,
    }
}

async fn task_places(firm_id: i64, ids: Vec<i64>) -> laravel::Result<HashMap<i64, (String, Option<i64>)>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = db::query!("SELECT id, area, legal_case_id FROM tasks WHERE firm_id = {firm_id} AND id IN ({...ids})")
        .select_as::<(i64, String, Option<i64>)>()
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, area, case_id)| (id, (area, case_id)))
        .collect())
}

async fn appointment_places(firm_id: i64, ids: Vec<i64>) -> laravel::Result<HashMap<i64, (String, civil::Date)>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows =
        db::query!("SELECT id, area, starts_at FROM appointments WHERE firm_id = {firm_id} AND id IN ({...ids})")
            .select_as::<(i64, String, Timestamp)>()
            .await?;
    let mut places = HashMap::with_capacity(rows.len());
    for (id, area, starts_at) in rows {
        places.insert(id, (area, starts_at.in_tz(FIRM_TIMEZONE)?.date()));
    }
    Ok(places)
}

async fn interaction_contacts(firm_id: i64, ids: Vec<i64>) -> laravel::Result<HashMap<i64, i64>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows =
        db::query!("SELECT id, contact_id FROM contact_interactions WHERE firm_id = {firm_id} AND id IN ({...ids})")
            .select_as::<(i64, i64)>()
            .await?;
    Ok(rows.into_iter().collect())
}
