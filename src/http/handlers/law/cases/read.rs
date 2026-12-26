use super::*;

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<CaseFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::view_any, ctx.firm.id).await?;

    let condition = filter_condition(&user, ctx.firm.id, &filters)?;
    let page = LegalCase::query()
        .filter(condition)
        .order_by(LegalCase::updated_at.desc())
        .order_by(LegalCase::id.desc())
        .paginate(PER_PAGE)
        .await?
        .with_query_string();

    let client_names = contact_names(ctx.firm.id, page.items().iter().filter_map(|c| c.contact_id)).await?;
    let user_names = user_names(page.items().iter().filter_map(|c| c.responsible_user_id)).await?;
    let cases = page.map(|c| case_row(c, &client_names, &user_names));

    let members = firm_members(ctx.firm.id).await?;
    let can_manage = LegalCasePolicy::create(&user, ctx.firm.id).await;
    let missing_closing_dates = count_missing_closing_dates(&user, ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Law/Cases/Index",
        props! {
            firm => ctx.firm,
            cases => cases,
            filters => filters,
            members => members,
            practice_areas => practice_area_options(),
            client_polos => CLIENT_POLOS,
            can_manage => can_manage,
            missing_closing_dates => missing_closing_dates,
        },
    )
    .without_ssr())
}

fn filter_condition(user: &User, firm_id: i64, filters: &CaseFilters) -> laravel::Result<laravel::db::Condition> {
    let mut condition = LegalCase::visible_to(user.id, firm_id);
    let term = filters.q.trim();
    if !term.is_empty() {
        condition &= search_condition(firm_id, term)?;
    }
    if let Some(status) = &filters.status {
        condition &= LegalCase::status.eq(status.clone());
    }
    if let Some(case_type) = &filters.case_type {
        condition &= LegalCase::case_type.eq(case_type.clone());
    }
    if let Some(area) = &filters.practice_area {
        condition &= LegalCase::practice_area.eq(area.clone());
    }
    if let Some(polo) = &filters.client_polo {
        condition &= LegalCase::client_polo.eq(polo.clone());
    }
    if let Some(responsible) = filters.responsible_user_id {
        condition &= LegalCase::responsible_user_id.eq(responsible);
    }
    Ok(condition)
}

fn case_row(c: LegalCase, client_names: &HashMap<i64, String>, user_names: &HashMap<i64, String>) -> CaseRow {
    let has_unreadable_text = c.has_unreadable_text();
    let confidentiality_level = c.effective_confidentiality_level().to_string();
    let text = c.text();
    CaseRow {
        client_name: c.contact_id.and_then(|id| client_names.get(&id).cloned()),
        responsible_name: c.responsible_user_id.and_then(|id| user_names.get(&id).cloned()),
        id: c.id,
        title: text.title,
        case_type: c.case_type,
        case_number: text.case_number,
        has_unreadable_text,
        subject: text.subject,
        is_sealed: c.is_sealed,
        confidentiality_level,
        status: c.status,
        practice_area: c.practice_area,
        client_polo: c.client_polo,
        court: c.court,
        updated_at: c.updated_at,
    }
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    process_config: laravel::config::Section<crate::config::services::ProcessMonitoring>,
    process_override: laravel::container::Inject<crate::services::process_monitoring::ProcessSourceOverride>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::view, &legal_case).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_DOSSIER).await?;
    if !legal_case.is_sealed && legal_case.confidentiality_level == LEVEL_CONFIDENCIAL {
        ConfidentialAccessLog::record_case_open(ctx.firm.id, legal_case.id, user.id, None).await?;
    }

    let mut props = Props::new();
    insert_records(&mut props, ctx.firm.id, &legal_case).await?;
    insert_permissions(&mut props, &user, &ctx.firm, &legal_case).await;
    insert_portal(&mut props, ctx.firm.id, &legal_case).await?;
    props.insert("portal_releases", case_releases(&user, &legal_case).await?);
    insert_sections(&mut props, &user, &legal_case).await?;
    insert_dossier_extras(&mut props, &user, &legal_case, &process_config, &process_override).await?;
    props.insert("practice_areas", practice_area_options());
    props.insert("firm", ctx.firm);
    props.insert("conflict_status", legal_case.conflict_status.clone());
    props.insert("conflict_client_merged", crm_conflicts::asks_again(&legal_case).await?);
    props.insert(
        "conflict_frequent_parties",
        crm_conflicts::marked_in_case(&legal_case).await?,
    );
    props.insert("legal_case", CaseView::from(legal_case));
    Ok(inertia::render("Erp/Law/Cases/Show", props)
        .without_ssr()
        .encrypt_history(true)
        .with_header("cache-control", "private, no-store"))
}

async fn insert_dossier_extras(
    props: &mut Props,
    user: &User,
    legal_case: &LegalCase,
    process_config: &crate::config::services::ProcessMonitoring,
    process_override: &crate::services::process_monitoring::ProcessSourceOverride,
) -> laravel::Result<()> {
    // Court movements (#70): boxed, because this handler's future is already large.
    let process_monitoring = Box::pin(super::super::process_monitoring::dossier_section(
        user,
        legal_case,
        process_config,
        process_override,
    ))
    .await?;
    props.insert("process_monitoring", process_monitoring);
    let filing_packages = Box::pin(super::super::filing_packages::dossier_section(user, legal_case)).await?;
    props.insert("filing_packages", filing_packages);
    if legal_case.case_type == CASE_TYPE_JUDICIAL {
        props.insert(
            "calendar_place",
            Box::pin(calendar_place::section(user, legal_case)).await?,
        );
    }
    let explanations = Box::pin(super::super::case_act_explanations::dossier_section(user, legal_case)).await?;
    props.insert("act_explanations", explanations.act_explanations);
    props.insert("explainable_acts", explanations.explainable_acts);
    Ok(())
}

/// The client, responsible lawyer, deadlines, tasks and activity of the case.
async fn insert_records(props: &mut Props, firm_id: i64, legal_case: &LegalCase) -> laravel::Result<()> {
    let client = match legal_case.contact_id {
        Some(id) => {
            db::table("contacts")
                .select(["id", "name", "email", "phone"])
                .filter(Contact::id.eq(id) & Contact::firm_id.eq(firm_id))
                .first::<ClientSummary>()
                .await?
        }
        None => None,
    };
    let responsible = match legal_case.responsible_user_id {
        Some(id) => User::find(id).await?.map(|u| PersonSummary { id: u.id, name: u.name }),
        None => None,
    };
    props.insert("client", client);
    props.insert("responsible", responsible);
    props.insert("deadlines", deadline_rows(firm_id, legal_case.id).await?);
    props.insert("tasks", task_rows(firm_id, legal_case.id).await?);
    props.insert("activity", activity_rows(firm_id, legal_case.id).await?);
    Ok(())
}

async fn deadline_rows(firm_id: i64, case_id: i64) -> laravel::Result<Vec<DeadlineRow>> {
    let under_review = crate::models::PublicationReview::pending_by_deadline(firm_id).await?;
    let moved = Deadline::moved_publication_ids(firm_id).await?;
    let deadlines = Deadline::query()
        .filter(Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.eq(case_id))
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .get()
        .await?;
    Ok(deadlines
        .into_iter()
        .map(|d| DeadlineRow {
            id: d.id,
            title: d.title,
            kind: d.kind,
            soft_deadline: d.soft_deadline,
            fatal_deadline: d.fatal_deadline,
            completed_at: d.completed_at,
            cancelled_at: d.cancelled_at,
            publication_review_id: under_review.get(&d.id).copied(),
            portal_visible: d.portal_visible,
            portal_held: moved.contains(&d.id),
        })
        .collect())
}

async fn task_rows(firm_id: i64, case_id: i64) -> laravel::Result<Vec<TaskRow>> {
    let tasks = Task::query()
        .filter(Task::firm_id.eq(firm_id) & Task::legal_case_id.eq(case_id))
        .order_by(Task::due_on.asc())
        .order_by(Task::id.asc())
        .get()
        .await?;
    let assignee_names = user_names(tasks.iter().filter_map(|t| t.assignee_id)).await?;
    Ok(tasks
        .into_iter()
        .map(|t| TaskRow {
            assignee_name: t.assignee_id.and_then(|id| assignee_names.get(&id).cloned()),
            id: t.id,
            title: t.title,
            status: t.status,
            area: t.area,
            due_on: t.due_on,
        })
        .collect())
}

/// The people an entry is about: who was added, removed or made responsible, and who was responsible before.
fn people_in(log: &ActivityLog) -> (Option<i64>, Option<i64>) {
    let id = |key: &str| log.metadata[key].as_i64();
    match log.action.as_str() {
        "legal_case.member_added" | "legal_case.member_removed" => (id("user_id"), None),
        "legal_case.responsible_changed" => (id("to"), id("from")),
        "legal_case.handed_over" => (id("to_user_id"), id("from_user_id")),
        _ => (None, None),
    }
}

async fn activity_rows(firm_id: i64, case_id: i64) -> laravel::Result<Vec<ActivityRow>> {
    let logs = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm_id)
                & ActivityLog::subject_type.eq(SUBJECT_TYPE)
                & ActivityLog::subject_id.eq(case_id),
        )
        .order_by(ActivityLog::created_at.desc())
        .order_by(ActivityLog::id.desc())
        .limit(ACTIVITY_LIMIT)
        .get()
        .await?;
    // Collected before the query: a borrowing iterator held over it makes the handler's future too general to check.
    let mut mentioned: Vec<i64> = Vec::new();
    for log in &logs {
        let (person, previous) = people_in(log);
        mentioned.extend([log.user_id, person, previous].into_iter().flatten());
    }
    let names = user_names(mentioned.into_iter()).await?;
    let name = |id: Option<i64>| id.and_then(|id| names.get(&id).cloned());
    Ok(logs
        .into_iter()
        .map(|l| ActivityRow {
            user_name: name(l.user_id),
            person_name: name(people_in(&l).0),
            previous_name: name(people_in(&l).1),
            id: l.id,
            metadata: shown_metadata(&l.action, l.metadata),
            action: l.action,
            created_at: l.created_at,
        })
        .collect())
}

/// The counts of a conflict check include matches in cases that the reader may not know of (#519).
fn shown_metadata(action: &str, metadata: serde_json::Value) -> serde_json::Value {
    match action {
        "legal_case.conflict_checked" | "legal_case.conflict_cleared" | crm_conflicts::CONFLICT_RESET => json!({}),
        _ => metadata,
    }
}

async fn insert_permissions(props: &mut Props, user: &User, firm: &crate::models::Firm, legal_case: &LegalCase) {
    let firm_id = firm.id;
    props.insert("can_manage", LegalCasePolicy::update(user, legal_case).await);
    props.insert("can_generate_documents", can_generate_documents(user, legal_case).await);
    props.insert(
        "can_log_expenses",
        crate::models::CaseExpensePolicy::log(user, firm_id).await,
    );
    props.insert("can_view_fees", crate::models::FinancePolicy::view(user, firm_id).await);
    props.insert(
        "can_validate_documents",
        crate::models::DocumentRequirementPolicy::manage(user, firm_id).await,
    );
    props.insert(
        "can_manage_portal",
        crate::models::PortalAccessPolicy::manage(user, firm_id).await,
    );
    insert_ai_setting(props, user, firm).await;
}

async fn insert_ai_setting(props: &mut Props, user: &User, firm: &crate::models::Firm) {
    let ai_off = crate::services::agent_runtime::erp_ai_off_notice(
        user,
        laravel::config().section::<crate::config::services::Gemini>(),
        firm,
    )
    .await;
    props.insert("ai_validation_enabled", ai_off.is_none());
    props.insert("ai_off", ai_off);
}

/// The form fills in the client of the case, so it opens only for a person who may see contacts.
async fn can_generate_documents(user: &User, legal_case: &LegalCase) -> bool {
    DocumentTemplatePolicy::generate(user, &legal_case.firm_id).await
        && (legal_case.contact_id.is_none() || ContactPolicy::view_any(user, legal_case.firm_id).await)
}

/// Client-portal settings and the publications shown there (never for sealed cases).
async fn insert_portal(props: &mut Props, firm_id: i64, legal_case: &LegalCase) -> laravel::Result<()> {
    props.insert("portal_enabled", legal_case.portal_enabled);
    let summary = legal_case
        .portal_status_summary_encrypted
        .read("legal_cases", legal_case.id);
    props.insert("portal_summary_unreadable", summary.is_err());
    props.insert("portal_status_summary", summary.ok().flatten().cloned());
    let publications = if legal_case.is_sealed {
        Vec::new()
    } else {
        portal_publications(firm_id, legal_case.id).await?
    };
    props.insert("portal_publications", publications);
    Ok(())
}

async fn portal_publications(firm_id: i64, case_id: i64) -> laravel::Result<Vec<serde_json::Value>> {
    use crate::models::Publication;
    let publications = Publication::query()
        .filter(Publication::firm_id.eq(firm_id) & Publication::legal_case_id.eq(Some(case_id)))
        .order_by(Publication::availability_date.desc())
        .order_by(Publication::id.desc())
        .limit(30)
        .get()
        .await?;
    Ok(publications
        .into_iter()
        .map(|p| {
            let summary = p.portal_summary_encrypted.read("publications", p.id);
            json!({
                "id": p.id,
                "availability_date": p.availability_date,
                "document_type": p.document_type,
                "portal_visible": p.portal_visible,
                "portal_summary": summary.ok().flatten(),
                "portal_summary_unreadable": summary.is_err(),
                "portal_summary_approved_at": p.portal_summary_approved_at,
            })
        })
        .collect())
}

/// Sections owned by other modules: confidentiality, court events, stalls and document requirements.
async fn insert_sections(props: &mut Props, user: &User, legal_case: &LegalCase) -> laravel::Result<()> {
    let confidentiality: Confidentiality = confidentiality::for_case(user, legal_case).await?;
    props.insert("confidentiality", confidentiality);
    props.insert("access", case_access::for_case(user, legal_case).await?);
    props.insert(
        "court_events",
        super::super::court_events::dossier_section(user, legal_case).await?,
    );
    props.insert(
        "stall_periods",
        super::super::case_stall_periods::dossier_section(user, legal_case).await?,
    );
    let (requirements, contacts, vault_documents) =
        super::super::document_requirements::dossier_section(user, legal_case).await?;
    props.insert("document_requirements", requirements);
    props.insert("case_contacts", contacts);
    props.insert("case_vault_documents", vault_documents);
    props.insert(
        "document_expected_kinds",
        super::super::document_requirements::expected_kind_options(),
    );
    Ok(())
}
