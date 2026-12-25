//! Início (`/erp`, #392): the indicators and lists of the approved board, read-only and from existing data.
//!
//! Every block goes through the policy and the query rules of the module that owns it, so it shows what that module's
//! page shows this user and nothing more. A block is `None` when the user lacks its permission. It is also `None` when
//! it failed: the error is reported and the rest of the page still loads.

mod agenda;
mod deadlines;
mod first_steps;
mod kpis;
mod publications;

use std::collections::HashMap;

use laravel::time::{Timestamp, civil};
use serde::Serialize;

use super::publication_ops::{self, PublicationOpsWidget};
use crate::http::handlers::law::stagnation_alerts::{DashboardSummary, dashboard_summary};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{DeadlinePolicy, FirmUser, LegalCase, PublicationPolicy, User};
use crate::support::deadlines::is_in_recess;
use crate::support::local_time::TIMEZONE;

use agenda::{AgendaEntry, Span};
use deadlines::DeadlineEntry;
use first_steps::Step;
use kpis::Kpis;
use publications::PublicationEntry;

pub struct Board {
    pub today: Today,
    pub first_steps: Option<Vec<Step>>,
    pub stagnation_alerts: Option<DashboardSummary>,
    pub publication_ops: Option<PublicationOpsWidget>,
    pub kpis: Kpis,
    pub deadlines: Option<Vec<DeadlineEntry>>,
    /// Open deadlines without anybody who can answer for them.
    pub deadlines_waiting: Option<usize>,
    pub publications: Option<Vec<PublicationEntry>>,
    pub agenda: Option<Vec<AgendaEntry>>,
    pub agenda_span: Span,
    /// The last day `agenda` covers.
    pub agenda_until: civil::Date,
}

#[laravel::query]
pub struct BoardFilters {
    /// How far ahead the agenda looks: `semana` or `mes`. Anything else is today.
    pub agenda: Option<String>,
}

/// What the greeting needs, in America/Sao_Paulo.
#[derive(Serialize)]
pub struct Today {
    date: civil::Date,
    /// `manha` (05:00 to 11:59), `tarde` (12:00 to 17:59) or `noite`.
    period: &'static str,
    first_name: String,
    /// Between 20/12 and 20/01, when procedural deadlines do not run (CPC Art. 220).
    recess: bool,
}

/// Who is looking, and when. The clock is read once, so every block agrees on which day "today" is.
struct Viewer<'a> {
    user: &'a User,
    member: &'a FirmUser,
    firm_id: i64,
    now: Timestamp,
    /// The date in America/Sao_Paulo.
    today: civil::Date,
    /// Policies shared by an indicator and a list.
    sees_deadlines: bool,
    sees_publications: bool,
}

pub async fn board(user: &User, ctx: &FirmContext, filters: &BoardFilters) -> laravel::Result<Board> {
    let now = laravel::now().in_tz(TIMEZONE)?;
    let firm_id = ctx.firm.id;
    let viewer = Viewer {
        user,
        member: &ctx.membership,
        firm_id,
        now: now.timestamp(),
        today: now.date(),
        sees_deadlines: DeadlinePolicy::view_any(user, firm_id).await,
        sees_publications: PublicationPolicy::view_any(user, firm_id).await,
    };
    let stagnation_alerts = block(Box::pin(dashboard_summary(user, firm_id)).await);
    let publication_ops = block(Box::pin(publication_ops::widget(user, firm_id)).await);
    let agenda_span = Span::from_query(filters.agenda.as_deref());

    Ok(Board {
        today: Today {
            date: viewer.today,
            period: period(now.hour()),
            first_name: first_name(&user.name),
            recess: is_in_recess(viewer.today),
        },
        kpis: Box::pin(kpis::load(
            &viewer,
            stagnation_alerts.as_ref(),
            publication_ops.as_ref(),
        ))
        .await,
        deadlines: block(Box::pin(deadlines::nearest(&viewer)).await),
        deadlines_waiting: block(Box::pin(deadlines::waiting(&viewer)).await),
        publications: block(Box::pin(publications::newest(&viewer)).await),
        agenda: block(Box::pin(agenda::own_items(&viewer, agenda_span)).await),
        agenda_span,
        agenda_until: agenda_span.last_day(viewer.today),
        first_steps: block(Box::pin(first_steps::load(&viewer)).await),
        stagnation_alerts,
        publication_ops,
    })
}

/// A block's data, or `None` after reporting its error.
fn block<T>(result: laravel::Result<Option<T>>) -> Option<T> {
    result.unwrap_or_else(|error| {
        laravel::report(error);
        None
    })
}

impl Viewer<'_> {
    /// The cases among `ids` this user may see (sealed and confidential cases, #28), by id.
    async fn visible_cases(&self, ids: Vec<i64>) -> laravel::Result<HashMap<i64, LegalCase>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let cases = LegalCase::query()
            .filter(LegalCase::id.is_in(ids) & LegalCase::visible_to(self.user.id, self.firm_id))
            .get()
            .await?;
        Ok(cases.into_iter().map(|case| (case.id, case)).collect())
    }
}

/// The CNJ number, or the title of a case that has none, as the Prazos page labels a case.
fn case_label(case: &LegalCase) -> String {
    let text = case.text();
    text.case_number.unwrap_or(text.title)
}

fn period(hour: i8) -> &'static str {
    match hour {
        5..=11 => "manha",
        12..=17 => "tarde",
        _ => "noite",
    }
}

/// "Dra. Helena Duarte" is greeted as Helena.
fn first_name(name: &str) -> String {
    let is_title = |word: &str| ["dr", "dra", "sr", "sra", "prof", "profa"].contains(&word.trim_end_matches('.'));
    let mut words = name.split_whitespace();
    let named = words.clone().find(|word| !is_title(&word.to_lowercase()));
    named.or_else(|| words.next()).unwrap_or_default().to_owned()
}
