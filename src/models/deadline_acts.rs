//! The acts of the court a deadline came from: the publications and the communications of the Domicílio (#519).

use crate::models::Publication;
use crate::models::domicilio::DomicilioCommunication;
use crate::models::publication::PublicationDeadline;

/// Who did the act, as the court wrote it.
pub struct Act {
    pub organ: Option<String>,
    pub court: Option<String>,
}

impl Act {
    pub fn of_publication(publication: &Publication) -> Self {
        Self {
            organ: publication.court_unit.clone(),
            court: Some(publication.tribunal.clone()),
        }
    }

    pub fn of_communication(communication: &DomicilioCommunication) -> Self {
        Self {
            organ: communication.court_unit.clone(),
            court: communication.court_name.clone(),
        }
    }
}

/// Empty for a deadline that a person typed in.
pub async fn acts_of(firm_id: i64, deadline_id: i64) -> laravel::Result<Vec<Act>> {
    let sources = PublicationDeadline::query()
        .filter(PublicationDeadline::firm_id.eq(firm_id) & PublicationDeadline::deadline_id.eq(deadline_id))
        .select_column(PublicationDeadline::publication_id);
    let publications = Publication::query()
        .filter(Publication::firm_id.eq(firm_id) & Publication::id.is_in(sources))
        .get()
        .await?;
    let communications = DomicilioCommunication::query()
        .filter(DomicilioCommunication::firm_id.eq(firm_id) & DomicilioCommunication::deadline_id.eq(deadline_id))
        .get()
        .await?;
    let published = publications.iter().map(Act::of_publication);
    Ok(published
        .chain(communications.iter().map(Act::of_communication))
        .collect())
}
