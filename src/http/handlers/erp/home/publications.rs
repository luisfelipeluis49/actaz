//! "Intimações": the first rows of the publications inbox as it opens, i.e. what still waits for triage.

use laravel::time::civil;
use serde::Serialize;

use super::{Viewer, case_label};
use crate::models::Publication;
use crate::services::publications::inbox::{scope, show_path};
use crate::support::lenient_encrypted::UNREADABLE_TEXT;

const LISTED: u64 = 3;
/// The inbox's default filter.
const INBOX_FILTER: &str = "pending";

#[derive(Serialize)]
pub struct PublicationEntry {
    id: i64,
    /// The CNJ number of the publication, or the label of the case it is linked to.
    case_label: Option<String>,
    /// The tribunal, e.g. `TJSP`.
    court: String,
    /// The communication type, e.g. "Intimação".
    kind: Option<String>,
    /// The day it was made available (disponibilização), which is the date the inbox sorts by. Not the legal
    /// publication date, which is the next business day (CPC Art. 224 §2º).
    published_on: civil::Date,
    /// Never opened by anyone in the firm.
    is_new: bool,
    href: String,
}

pub async fn newest(viewer: &Viewer<'_>) -> laravel::Result<Option<Vec<PublicationEntry>>> {
    if !viewer.sees_publications {
        return Ok(None);
    }
    let publications = Publication::query()
        .filter(scope(viewer.user.id, viewer.firm_id, INBOX_FILTER))
        .order_by(Publication::availability_date.desc())
        .order_by(Publication::id.desc())
        .limit(LISTED)
        .get()
        .await?;
    // A court communication carries its case number (Res. CNJ 455/2022, Art. 12 §1º); the case is only a fallback.
    let unnumbered = publications
        .iter()
        .filter(|p| !matches!(p.real_case_number(), Ok(Some(_))));
    let cases = viewer
        .visible_cases(unnumbered.filter_map(|p| p.legal_case_id).collect())
        .await?;

    Ok(Some(
        publications
            .into_iter()
            .map(|publication| {
                let linked = publication.legal_case_id.and_then(|id| cases.get(&id));
                let number = publication.real_case_number();
                let lost = number.is_err().then(|| UNREADABLE_TEXT.to_owned());
                let label = number.ok().flatten().or_else(|| linked.map(case_label)).or(lost);
                entry(publication, label)
            })
            .collect(),
    ))
}

fn entry(publication: Publication, case_label: Option<String>) -> PublicationEntry {
    PublicationEntry {
        case_label,
        is_new: publication.is_new(),
        href: show_path(publication.id),
        id: publication.id,
        court: publication.tribunal,
        kind: publication.communication_type,
        published_on: publication.availability_date,
    }
}
