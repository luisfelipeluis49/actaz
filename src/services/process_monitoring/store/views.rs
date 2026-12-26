use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// Read models
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
pub struct MonitorView {
    pub id: i64,
    pub legal_case_id: i64,
    pub tribunal: String,
    pub provider: String,
    pub active: bool,
    pub last_checked_at: Option<String>,
    pub last_error: Option<String>,
    pub consecutive_failures: i32,
    pub revision: i64,
    pub new_count: i64,
    pub is_sealed: bool,
    pub sealed_monitoring_opted_in: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct CandidateCase {
    pub id: i64,
    pub label: String,
    pub is_sealed: bool,
    pub sealed_monitoring_opted_in: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct MovementView {
    pub id: i64,
    pub occurred_at: String,
    pub code: Option<String>,
    pub description: String,
    pub status: String,
    pub revision: i64,
}

#[derive(FromRow)]
pub(super) struct MonitorRow {
    pub(super) id: i64,
    pub(super) legal_case_id: i64,
    pub(super) tribunal: String,
    pub(super) provider: String,
    pub(super) active: bool,
    pub(super) last_checked_at: Option<String>,
    pub(super) last_error: Option<String>,
    pub(super) consecutive_failures: i32,
    pub(super) revision: i64,
    pub(super) new_count: i64,
    pub(super) is_sealed: bool,
    pub(super) sealed_monitoring_opted_in: bool,
}

impl MonitorRow {
    fn into_view(self) -> MonitorView {
        MonitorView {
            id: self.id,
            legal_case_id: self.legal_case_id,
            tribunal: self.tribunal,
            provider: self.provider,
            active: self.active,
            last_checked_at: self.last_checked_at,
            last_error: self.last_error.map(|code| super::super::error_label(&code).to_string()),
            consecutive_failures: self.consecutive_failures,
            revision: self.revision,
            new_count: self.new_count,
            is_sealed: self.is_sealed,
            sealed_monitoring_opted_in: self.sealed_monitoring_opted_in,
        }
    }
}

/// Monitors of the given cases (comma-separated ids), with the count of new movements. One query for every reader.
pub(super) async fn fetch_monitors(firm_id: i64, case_ids: String) -> laravel::Result<Vec<MonitorView>> {
    let rows = query!(
        "SELECT monitor.id, monitor.legal_case_id, monitor.tribunal, monitor.provider, monitor.active,
                to_char(monitor.last_checked_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS last_checked_at,
                monitor.last_error, monitor.consecutive_failures, monitor.revision,
                (SELECT count(*) FROM process_movements AS m
                    WHERE m.firm_id = monitor.firm_id AND m.monitor_id = monitor.id AND m.status = 'nova') AS new_count,
                lc.is_sealed, lc.sealed_monitoring_opted_in
            FROM process_monitors AS monitor
            JOIN legal_cases AS lc ON lc.firm_id = monitor.firm_id AND lc.id = monitor.legal_case_id
            WHERE monitor.firm_id = {firm_id}
                AND monitor.legal_case_id = ANY(string_to_array({case_ids}, ',')::bigint[])
            ORDER BY monitor.active DESC, monitor.id DESC"
    )
    .select_as::<MonitorRow>()
    .await?;
    Ok(rows.into_iter().map(MonitorRow::into_view).collect())
}

/// Monitors of the cases this user may see (case visibility is applied in SQL, so a hidden case's monitor is absent).
pub async fn monitors_visible_to(user_id: i64, firm_id: i64) -> laravel::Result<Vec<MonitorView>> {
    // Start from the monitored cases (ids only, ordered), then keep the ones this user may see. Filtering visible cases
    // first with a LIMIT would drop monitors of every case past the first page.
    let monitored: Vec<i64> = query!(
        "SELECT legal_case_id FROM process_monitors WHERE firm_id = {firm_id}
            ORDER BY active DESC, id DESC"
    )
    .select_as::<i64>()
    .await?;
    let mut visible: std::collections::HashSet<i64> = std::collections::HashSet::new();
    for chunk in monitored.chunks(1000) {
        let ids: Vec<i64> = chunk.to_vec();
        let found = LegalCase::query()
            .filter(LegalCase::visible_to(user_id, firm_id) & LegalCase::id.is_in(&ids))
            .order_by(LegalCase::id.asc())
            .get()
            .await?;
        visible.extend(found.into_iter().map(|case| case.id));
    }
    if visible.is_empty() {
        return Ok(Vec::new());
    }
    let mut ids: Vec<i64> = visible.into_iter().collect();
    ids.sort_unstable();
    let mut views = fetch_monitors(firm_id, ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")).await?;
    views.truncate(usize::try_from(MAX_LIST).unwrap_or(500));
    Ok(views)
}

#[derive(FromRow)]
pub(super) struct MovementRow {
    pub(super) id: i64,
    pub(super) occurred_at: String,
    pub(super) code: Option<String>,
    pub(super) description_encrypted: LenientEncrypted<String>,
    pub(super) status: String,
    pub(super) revision: i64,
}

/// The dossier section: the case's monitor and its latest movements. The caller has already proved the case is visible.
pub async fn case_section(
    firm_id: i64,
    legal_case_id: i64,
    limit: i64,
) -> laravel::Result<Option<(MonitorView, Vec<MovementView>)>> {
    let monitor = fetch_monitors(firm_id, legal_case_id.to_string())
        .await?
        .into_iter()
        .next();
    let Some(monitor) = monitor else {
        return Ok(None);
    };
    let monitor_id = monitor.id;
    let rows = query!(
        "SELECT id, to_char(occurred_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS occurred_at,
                code, description_encrypted, status, revision
            FROM process_movements
            WHERE firm_id = {firm_id} AND monitor_id = {monitor_id}
            ORDER BY occurred_at DESC, id DESC
            LIMIT {limit}"
    )
    .select_as::<MovementRow>()
    .await?;
    let movements = rows
        .into_iter()
        .map(|row| MovementView {
            id: row.id,
            occurred_at: row.occurred_at,
            code: row.code,
            description: shown(&row.description_encrypted, "process_movements", row.id),
            status: row.status,
            revision: row.revision,
        })
        .collect();
    Ok(Some((monitor, movements)))
}

/// Visible judicial cases that carry a valid CNJ number and are not actively monitored: the "enable" choices.
/// Sealed cases are included only when an Administrator has explicitly opted them in (#204).
pub async fn candidate_cases(user_id: i64, firm_id: i64) -> laravel::Result<Vec<CandidateCase>> {
    let cases = LegalCase::query()
        .filter(
            LegalCase::visible_to(user_id, firm_id)
                & LegalCase::case_type.eq(crate::models::legal_case::CASE_TYPE_JUDICIAL)
                & (LegalCase::is_sealed.eq(false) | LegalCase::sealed_monitoring_opted_in.eq(true))
                & LegalCase::id.is_not_in(
                    ProcessMonitor::query()
                        .filter(ProcessMonitor::firm_id.eq(firm_id) & ProcessMonitor::active.eq(true))
                        .select_column(ProcessMonitor::legal_case_id),
                ),
        )
        .order_by(LegalCase::id.desc())
        .limit(MAX_LIST)
        .get()
        .await?;
    Ok(cases
        .into_iter()
        .filter_map(|case| {
            let text = case.text();
            let number = CnjNumber::parse(text.case_number.as_deref()?).ok()?;
            Some(CandidateCase {
                id: case.id,
                label: format!("{} — {}", number, text.title),
                is_sealed: case.is_sealed,
                sealed_monitoring_opted_in: case.sealed_monitoring_opted_in,
            })
        })
        .collect())
}

/// The title of a case for the status page; callers only pass cases the user may see.
pub async fn case_titles(
    user_id: i64,
    firm_id: i64,
    ids: &[i64],
) -> laravel::Result<std::collections::HashMap<i64, String>> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let cases = LegalCase::query()
        .filter(LegalCase::visible_to(user_id, firm_id) & LegalCase::id.is_in(ids.to_vec()))
        .get()
        .await?;
    Ok(cases
        .into_iter()
        .map(|case| {
            let text = case.text();
            let label = match text.case_number {
                Some(number) => format!("{number} — {}", text.title),
                None => text.title,
            };
            (case.id, label)
        })
        .collect())
}
