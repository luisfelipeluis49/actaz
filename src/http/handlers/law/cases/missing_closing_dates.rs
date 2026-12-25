//! Closed and archived cases without a closing date (#519). Until 2026-12-25 closing a case did not fill it in, and
//! without it the 5 years of retention never start. The person who knows the case gives the date here.

use super::*;

const LIST: &str = "/erp/juridico/processos/sem-encerramento";

#[laravel::input]
pub struct ClosingDateInput {
    #[validate(
        required.message("Informe a data de encerramento."),
        date.message("Informe uma data válida.")
    )]
    pub closed_on: Option<civil::Date>,
}

impl ValidatesRequest for ClosingDateInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        CaseInput::authorize(request).await
    }
}

#[derive(Serialize)]
struct UndatedCase {
    id: i64,
    title: String,
    case_number: Option<String>,
    status: String,
    client_name: Option<String>,
    opened_on: Option<civil::Date>,
    /// The day on which somebody closed or archived the case here. A proposal, never saved by itself.
    ended_here_on: Option<civil::Date>,
}

fn undated(user: &User, firm_id: i64) -> laravel::db::Condition {
    LegalCase::visible_to(user.id, firm_id)
        & LegalCase::status.is_in(retention::FINAL_STATUSES.iter().map(|status| status.to_string()))
        & LegalCase::closed_on.is_null()
}

/// How many the person can correct: none for somebody who only reads.
pub(super) async fn count_missing_closing_dates(user: &User, firm_id: i64) -> laravel::Result<u64> {
    if !LegalCasePolicy::create(user, firm_id).await {
        return Ok(0);
    }
    LegalCase::query().filter(undated(user, firm_id)).count().await
}

pub async fn missing_closing_dates(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<impl IntoResponse> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::create, ctx.firm.id).await?;
    let firm_id = ctx.firm.id;
    let page = LegalCase::query()
        .filter(undated(&user, firm_id))
        .order_by(LegalCase::id.asc())
        .paginate(PER_PAGE)
        .await?;
    // The last case of the last page has its date now, and its message must reach the page before.
    if page.items().is_empty() && page.current_page() > 1 {
        request.session()?.reflash();
        return Ok(Redirect::to(format!("{LIST}?page={}", page.last_page())).into_response());
    }
    let cases = undated_rows(firm_id, page).await?;
    Ok(inertia::render(
        "Erp/Law/Cases/MissingClosingDates",
        props! { firm => ctx.firm, cases => cases, today => retention::today()? },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store")
    .into_response())
}

async fn undated_rows(
    firm_id: i64,
    page: laravel::pagination::Paginator<LegalCase>,
) -> laravel::Result<laravel::pagination::Paginator<UndatedCase>> {
    let client_names = contact_names(firm_id, page.items().iter().filter_map(|c| c.contact_id)).await?;
    let ended_on = ended_here_on(firm_id, page.items().iter().map(|c| c.id).collect()).await?;
    Ok(page.map(|c| {
        let text = c.text();
        UndatedCase {
            id: c.id,
            title: text.title,
            case_number: text.case_number,
            client_name: c.contact_id.and_then(|id| client_names.get(&id).cloned()),
            ended_here_on: ended_on.get(&c.id).copied(),
            status: c.status,
            opened_on: c.opened_on,
        }
    }))
}

/// The last day each case became closed or archived, from the activity log.
async fn ended_here_on(firm_id: i64, case_ids: Vec<i64>) -> laravel::Result<HashMap<i64, civil::Date>> {
    let logs = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm_id)
                & ActivityLog::subject_type.eq(SUBJECT_TYPE)
                & ActivityLog::action.eq("legal_case.status_changed")
                & ActivityLog::subject_id.is_in(case_ids),
        )
        .order_by(ActivityLog::id.asc())
        .get()
        .await?;
    let mut days = HashMap::new();
    for log in logs {
        let to = log.metadata["to"].as_str().unwrap_or_default();
        if let Some(case_id) = log.subject_id.filter(|_| retention::FINAL_STATUSES.contains(&to)) {
            days.insert(case_id, log.created_at.in_tz("America/Sao_Paulo")?.date());
        }
    }
    Ok(days)
}

/// Gives a closed case its date. Changing a date that is there belongs to the form of the case.
pub async fn set_closing_date(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<ClosingDateInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let seen = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &seen).await?;
    ensure_closed_after_opened(seen.opened_on, input.closed_on)?;
    ensure_not_in_the_future(input.closed_on)?;
    let saved = db::transaction(async |tx| save_closing_date(tx, &user, &seen, input.closed_on).await).await?;
    let status = if saved {
        "Data de encerramento salva."
    } else {
        "Este processo já tem data de encerramento ou foi reaberto."
    };
    Ok(Redirect::back().with("status", status))
}

/// `false` when the case has a date by now, or was reopened.
async fn save_closing_date(
    tx: &mut db::Transaction<'_>,
    user: &User,
    legal_case: &LegalCase,
    closed_on: Option<civil::Date>,
) -> laravel::Result<bool> {
    let (firm_id, case_id) = (legal_case.firm_id, legal_case.id);
    let changed = tx
        .query(
            "UPDATE legal_cases SET closed_on=$1::date,updated_at=now()
             WHERE firm_id=$2 AND id=$3 AND closed_on IS NULL AND status IN ('closed','archived')",
        )
        .bind(closed_on.map(|date| date.to_string()))
        .bind(firm_id)
        .bind(case_id)
        .update()
        .await?;
    if changed == 0 {
        return Ok(false);
    }
    crate::services::ged::recompute_case_documents_retention_in(tx, firm_id, case_id, &legal_case.status, closed_on)
        .await?;
    log_closing_date(firm_id, user.id, case_id).await?;
    Ok(true)
}

async fn log_closing_date(firm_id: i64, user_id: i64, case_id: i64) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(user_id),
        "legal_case.updated",
        Some(SUBJECT_TYPE),
        Some(case_id),
        json!({ "fields": ["closed_on"] }),
    )
    .await?;
    Ok(())
}
