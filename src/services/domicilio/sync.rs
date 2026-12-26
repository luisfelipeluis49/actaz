//! The scheduled Domicílio listing (#81 J2): metadata only, for client companies that are ready, then J4/J5 on every
//! pending communication. Off by default (`DOMICILIO_SYNC_ENABLED`).
//!
//! A client company is listed only when its monitoring is on, its J1 checklist is complete, its contract has not
//! ended, it has credentials, and at least one active representative (whose CPF goes in `On-behalf-Of`).

use laravel::model::{create, update};
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde_json::json;

use super::outcomes::{self, Applied};
use super::{ApiAuth, DomicilioApi, ListQuery, ListedCommunication, MAX_WINDOW_DAYS};
use crate::models::court::time_zone_for;
use crate::models::domicilio::{
    DomicilioClient, DomicilioCommunication, DomicilioCredential, DomicilioRepresentative,
    OUTCOME_CITATION_NOT_CONFIRMED, OUTCOME_PENDING, STATUS_AWARE, STATUS_CONTENT_OBTAINED, SUBJECT_CLIENT,
};
use crate::models::{LegalCase, record_activity};
use crate::support::blind_index::cnj_index;
use crate::support::cnj::CnjNumber;
use crate::support::deadlines::CourtRef;

/// Days re-listed before the watermark on every run, so status changes during the 10-day ciência periods are seen.
pub const OVERLAP_DAYS: i64 = 14;
/// How far back the first run (or a run after a long pause) goes.
pub const MAX_LOOKBACK_DAYS: i64 = 60;

/// What the page of the client shows when the fault is ours and not the portal's.
const INTERNAL_ERROR: &str = "Erro interno ao processar as comunicações. A próxima consulta tenta de novo.";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SyncSummary {
    pub clients: u32,
    pub failed_clients: u32,
    pub listed: u32,
    pub new: u32,
    pub deadlines: u32,
    pub alerts: u32,
}

/// Lists every ready client company of every firm and applies J4/J5. `today` is the São Paulo date of the run.
pub async fn sync_all(api: &dyn DomicilioApi, today: Date) -> laravel::Result<SyncSummary> {
    let clients = DomicilioClient::query()
        .filter(DomicilioClient::monitoring_enabled.eq(true) & DomicilioClient::contract_ended_on.is_null())
        .order_by(DomicilioClient::id.asc())
        .get()
        .await?;

    let mut summary = SyncSummary::default();
    for client in clients {
        if !client.checklist_complete() {
            continue;
        }
        summary.clients += 1;
        // One client's trouble must not keep the communications of all the others from being read.
        let result = sync_client(api, &client, today, &mut summary).await;
        let result = result.unwrap_or_else(|error| {
            tracing::error!(domicilio_client_id = client.id, %error, "the Domicílio sync of a client failed");
            Err(INTERNAL_ERROR.to_string())
        });
        summary.failed_clients += u32::from(result.is_err());
        // The only place that writes the error: `client` still holds what the row says, so the same error of two runs in
        // a row stays there.
        let mut client = client;
        update!(client {
            last_list_error: result.err().map(|reason| reason.chars().take(120).collect::<String>()),
        })
        .await?;
    }
    Ok(summary)
}

/// Notes the day of the listing and applies what is waiting. `false`: at least one communication failed.
async fn finish_listing(client: &DomicilioClient, today: Date, summary: &mut SyncSummary) -> laravel::Result<bool> {
    let mut client = client.clone();
    update!(client {
        listed_through: Some(today),
        last_listed_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let all_applied = apply_pending(&client, summary).await?;

    record_activity(
        Some(client.firm_id),
        None,
        "domicilio.listed",
        Some(SUBJECT_CLIENT),
        Some(client.id),
        json!({ "listed_through": today }),
    )
    .await?;
    Ok(all_applied)
}

/// One client company. The outer `Result` is a database error; the inner one a listing failure (a pt-BR reason,
/// stored on the client: no URL, CPF or credential).
pub async fn sync_client(
    api: &dyn DomicilioApi,
    client: &DomicilioClient,
    today: Date,
    summary: &mut SyncSummary,
) -> laravel::Result<Result<(), String>> {
    let Some(representative) = DomicilioRepresentative::for_listing(client).await? else {
        return Ok(Err("Nenhum representante ativo cadastrado.".to_string()));
    };
    let Some(mut credential) = DomicilioCredential::for_client(client.id).await? else {
        return Ok(Err("Credenciais da API não cadastradas.".to_string()));
    };
    let mut auth = match auth_for(client, &credential, &representative) {
        Ok(auth) => auth,
        Err(reason) => return Ok(Err(reason.to_string())),
    };
    if let Err(message) = ensure_tenant(api, &mut auth, &mut credential).await? {
        return Ok(Err(message));
    }
    if let Err(message) = list_and_store(api, client, &auth, today, summary).await? {
        return Ok(Err(message));
    }

    if finish_listing(client, today, summary).await? {
        return Ok(Ok(()));
    }
    Ok(Err(INTERNAL_ERROR.to_string()))
}

/// Resolves the API tenant (via `whoami`) and stores it on the credential when still unknown.
pub(super) async fn ensure_tenant(
    api: &dyn DomicilioApi,
    auth: &mut ApiAuth,
    credential: &mut DomicilioCredential,
) -> laravel::Result<Result<(), String>> {
    if auth.tenant_id.is_some() {
        return Ok(Ok(()));
    }
    match api.whoami(auth).await {
        Ok(tenant) => {
            update!(credential {
                tenant_id: Some(tenant.clone())
            })
            .await?;
            auth.tenant_id = Some(tenant);
            Ok(Ok(()))
        }
        Err(error) => Ok(Err(error.message_pt())),
    }
}

/// Lists every window since the watermark and stores the items; the inner `Err` is a listing failure.
async fn list_and_store(
    api: &dyn DomicilioApi,
    client: &DomicilioClient,
    auth: &ApiAuth,
    today: Date,
    summary: &mut SyncSummary,
) -> laravel::Result<Result<(), String>> {
    for query in windows(client.listed_through, today) {
        let items = match api.list(auth, &query).await {
            Ok(items) => items,
            Err(error) => return Ok(Err(error.message_pt())),
        };
        for item in items {
            summary.listed += 1;
            if store(client, item).await? {
                summary.new += 1;
            }
        }
    }
    Ok(Ok(()))
}

/// J4/J5 on every pending communication of the client. One that fails is undone as a whole, so the next run does not
/// create its deadline twice; it stays pending and does not stop the others; `false` when there was such a one.
async fn apply_pending(client: &DomicilioClient, summary: &mut SyncSummary) -> laravel::Result<bool> {
    let pending = DomicilioCommunication::query()
        .filter(
            DomicilioCommunication::domicilio_client_id.eq(client.id)
                & DomicilioCommunication::outcome.eq(OUTCOME_PENDING),
        )
        .order_by(DomicilioCommunication::id.asc())
        .get()
        .await?;
    let mut all_applied = true;
    for communication in pending {
        let id = communication.id;
        let applied = match outcomes::apply(client, &communication, None).await {
            Ok(applied) => applied,
            Err(error) => {
                tracing::error!(communication_id = id, %error, "a Domicílio communication could not be applied");
                all_applied = false;
                continue;
            }
        };
        match applied {
            Applied::DeadlineCreated(_) | Applied::DeadlineUpdated(_) => summary.deadlines += 1,
            Applied::CitationNotConfirmed | Applied::NeedsCase | Applied::DeadlineFailed | Applied::DeadlineKept(_) => {
                summary.alerts += 1
            }
            Applied::Unchanged | Applied::Waiting | Applied::Cancelled => {}
        }
    }
    Ok(all_applied)
}

/// 7-day windows (the API ignores wider ones) from the watermark minus [`OVERLAP_DAYS`] (at most
/// [`MAX_LOOKBACK_DAYS`] back) through `today`.
pub fn windows(listed_through: Option<Date>, today: Date) -> Vec<ListQuery> {
    let earliest = today.checked_sub(MAX_LOOKBACK_DAYS.days()).unwrap_or(today);
    let start = listed_through
        .and_then(|d| d.checked_sub(OVERLAP_DAYS.days()).ok())
        .unwrap_or(earliest)
        .max(earliest)
        .min(today);

    let mut windows = Vec::new();
    let mut from = start;
    while from <= today {
        let to = from
            .checked_add((MAX_WINDOW_DAYS - 1).days())
            .unwrap_or(today)
            .min(today);
        windows.push(ListQuery { from, to });
        let Ok(next) = to.checked_add(1.day()) else {
            break;
        };
        from = next;
    }
    windows
}

/// The inner `Err` is the reason for the user: a secret or a CPF that no key opens counts as not configured (#519).
pub fn auth_for(
    client: &DomicilioClient,
    credential: &DomicilioCredential,
    representative: &DomicilioRepresentative,
) -> Result<ApiAuth, &'static str> {
    let secret = credential.secret_for_api()?;
    Ok(ApiAuth {
        client_id: secret.client_id.clone(),
        client_secret: secret.client_secret.clone(),
        on_behalf_of: representative.cpf_for_api()?.to_string(),
        tenant_id: credential.tenant_id.clone(),
        cnpj: client.cnpj.clone(),
    })
}

/// Where a listed communication belongs: its court, calendar dates, linked case and CNJ blind index.
struct Placement {
    court: CourtRef,
    sent_on: Date,
    aware_on: Option<Date>,
    case_id: Option<i64>,
    index: Option<String>,
}

async fn place(client: &DomicilioClient, item: &ListedCommunication) -> laravel::Result<Placement> {
    let number = CnjNumber::parse(&item.process).ok();
    let court = number
        .as_ref()
        .and_then(|n| CourtRef::parse(&n.to_string()))
        .unwrap_or_default();
    let zone = time_zone_for(&court).await?;
    let (index, case_id) = match &number {
        Some(number) => (
            Some(cnj_index(client.firm_id, number)?),
            find_case_id(client, number).await?,
        ),
        None => (None, None),
    };
    Ok(Placement {
        sent_on: item.sent.date_in(&zone),
        aware_on: item.aware.map(|a| a.date_in(&zone)),
        court,
        case_id,
        index,
    })
}

/// Inserts or refreshes one listed communication; `true` when new. Never touches content: there is none in a
/// listing (J2).
async fn store(client: &DomicilioClient, item: ListedCommunication) -> laravel::Result<bool> {
    let place = place(client, &item).await?;
    let existing = DomicilioCommunication::query()
        .filter(
            DomicilioCommunication::domicilio_client_id.eq(client.id)
                & DomicilioCommunication::source_id.eq(item.source_id.clone()),
        )
        .first()
        .await?;
    if let Some(communication) = existing {
        refresh(communication, item, place.aware_on, place.case_id).await?;
        return Ok(false);
    }
    insert(client, item, place).await?;
    Ok(true)
}

async fn insert(client: &DomicilioClient, item: ListedCommunication, place: Placement) -> laravel::Result<()> {
    create!(DomicilioCommunication {
        firm_id: client.firm_id,
        domicilio_client_id: client.id,
        legal_case_id: place.case_id,
        source_id: item.source_id,
        source_process: item.process,
        case_number_index: place.index,
        court_ref: place.court.code(),
        court_name: item.court_name,
        court_unit: item.court_unit,
        communication_type: item.communication_type,
        intimation_kind: item.intimation_kind,
        personal: item.personal,
        sealed_at_source: item.sealed_at_source,
        term_length: item.term_length,
        term_unit: item.term_unit,
        sent_on: place.sent_on,
        ciencia_due_on: item.ciencia_due_on,
        portal_status: item.status,
        portal_ciencia_on: place.aware_on,
        portal_tacit: item.tacit,
        last_seen_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

async fn find_case_id(client: &DomicilioClient, number: &CnjNumber) -> laravel::Result<Option<i64>> {
    let case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(client.firm_id) & LegalCase::cnj_condition(client.firm_id, number)?)
        .first()
        .await?;
    Ok(case.map(|c| c.id))
}

/// Refreshes a known communication from a new listing. A process number that no key opens is written again: the same
/// communication always has the same number.
async fn refresh(
    mut communication: DomicilioCommunication,
    item: ListedCommunication,
    aware_on: Option<Date>,
    case_id: Option<i64>,
) -> laravel::Result<()> {
    if communication.process_number().is_err() {
        update!(communication {
            source_process: item.process.clone(),
        })
        .await?;
    }
    let legal_case_id = communication.legal_case_id.or(case_id);
    // A citation confirmed late in the portal: ciência happened, so the term runs and the deadline must exist
    // (the J4 alert and its task stay; see `outcomes::kept_alert`).
    let aware_now = [STATUS_AWARE, STATUS_CONTENT_OBTAINED].contains(&item.status.as_str()) && aware_on.is_some();
    let outcome = if communication.outcome == OUTCOME_CITATION_NOT_CONFIRMED && aware_now {
        OUTCOME_PENDING.to_string()
    } else {
        communication.outcome.clone()
    };
    update!(communication {
        legal_case_id: legal_case_id,
        outcome: outcome,
        portal_status: item.status,
        portal_ciencia_on: aware_on,
        portal_tacit: item.tacit,
        ciencia_due_on: item.ciencia_due_on,
        last_seen_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use laravel::time::civil::date;

    use super::*;

    #[test]
    fn windows_are_at_most_seven_days_and_overlap_the_watermark() {
        let today = date(2027, 3, 20);
        let first = windows(None, today);
        assert_eq!(first.first().map(|w| w.from), Some(date(2027, 1, 19)));
        assert_eq!(first.last().map(|w| w.to), Some(today));
        assert!(first.iter().all(|w| (w.to - w.from).get_days() < 7));

        let next = windows(Some(date(2027, 3, 19)), today);
        assert_eq!(
            next,
            vec![
                ListQuery {
                    from: date(2027, 3, 5),
                    to: date(2027, 3, 11)
                },
                ListQuery {
                    from: date(2027, 3, 12),
                    to: date(2027, 3, 18)
                },
                ListQuery {
                    from: date(2027, 3, 19),
                    to: date(2027, 3, 20)
                },
            ]
        );
    }
}
