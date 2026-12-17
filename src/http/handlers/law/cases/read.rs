use super::*;

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<CaseFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::view_any, ctx.firm.id).await?;

    let mut condition = LegalCase::visible_to(user.id, ctx.firm.id);
    let term = filters.q.trim();
    if !term.is_empty() {
        condition &= search_condition(ctx.firm.id, term)?;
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
    if let Some(responsible) = filters.responsible_user_id {
        condition &= LegalCase::responsible_user_id.eq(responsible);
    }

    let page = LegalCase::query()
        .filter(condition)
        .order_by(LegalCase::updated_at.desc())
        .order_by(LegalCase::id.desc())
        .paginate(PER_PAGE)
        .await?
        .with_query_string();

    let client_names = contact_names(ctx.firm.id, page.items().iter().filter_map(|c| c.contact_id)).await?;
    let user_names = user_names(page.items().iter().filter_map(|c| c.responsible_user_id)).await?;
    let cases = page.map(|c| {
        let confidentiality_level = c.effective_confidentiality_level().to_string();
        let text = c.text();
        CaseRow {
            client_name: c.contact_id.and_then(|id| client_names.get(&id).cloned()),
            responsible_name: c.responsible_user_id.and_then(|id| user_names.get(&id).cloned()),
            id: c.id,
            title: text.title,
            case_type: c.case_type,
            case_number: text.case_number,
            subject: text.subject,
            is_sealed: c.is_sealed,
            confidentiality_level,
            status: c.status,
            practice_area: c.practice_area,
            court: c.court,
            updated_at: c.updated_at,
        }
    });

    let members = firm_members(ctx.firm.id).await?;
    let can_manage = LegalCasePolicy::create(&user, ctx.firm.id).await;

    Ok(inertia::render(
        "Erp/Law/Cases/Index",
        props! {
            firm => ctx.firm,
            cases => cases,
            filters => filters,
            members => members,
            practice_areas => practice_area_options(),
            can_manage => can_manage,
        },
    )
    .without_ssr())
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

    let client = match legal_case.contact_id {
        Some(id) => {
            db::table("contacts")
                .select(["id", "name", "email", "phone"])
                .filter(Contact::id.eq(id) & Contact::firm_id.eq(ctx.firm.id))
                .first::<ClientSummary>()
                .await?
        }
        None => None,
    };
    let responsible = match legal_case.responsible_user_id {
        Some(id) => User::find(id).await?.map(|u| PersonSummary { id: u.id, name: u.name }),
        None => None,
    };

    let under_review = crate::models::PublicationReview::pending_by_deadline(ctx.firm.id).await?;
    let deadlines: Vec<DeadlineRow> = Deadline::query()
        .filter(Deadline::firm_id.eq(ctx.firm.id) & Deadline::legal_case_id.eq(legal_case.id))
        .order_by(Deadline::fatal_deadline.asc())
        .order_by(Deadline::id.asc())
        .get()
        .await?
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
        })
        .collect();

    let tasks = Task::query()
        .filter(Task::firm_id.eq(ctx.firm.id) & Task::legal_case_id.eq(legal_case.id))
        .order_by(Task::due_on.asc())
        .order_by(Task::id.asc())
        .get()
        .await?;
    let assignee_names = user_names(tasks.iter().filter_map(|t| t.assignee_id)).await?;
    let tasks: Vec<TaskRow> = tasks
        .into_iter()
        .map(|t| TaskRow {
            assignee_name: t.assignee_id.and_then(|id| assignee_names.get(&id).cloned()),
            id: t.id,
            title: t.title,
            status: t.status,
            area: t.area,
            due_on: t.due_on,
        })
        .collect();

    let logs = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(ctx.firm.id)
                & ActivityLog::subject_type.eq(SUBJECT_TYPE)
                & ActivityLog::subject_id.eq(legal_case.id),
        )
        .order_by(ActivityLog::created_at.desc())
        .order_by(ActivityLog::id.desc())
        .limit(ACTIVITY_LIMIT)
        .get()
        .await?;
    let actor_names = user_names(logs.iter().filter_map(|l| l.user_id)).await?;
    let activity: Vec<ActivityRow> = logs
        .into_iter()
        .map(|l| ActivityRow {
            user_name: l.user_id.and_then(|id| actor_names.get(&id).cloned()),
            id: l.id,
            action: l.action,
            metadata: l.metadata,
            created_at: l.created_at,
        })
        .collect();

    let confidentiality: Confidentiality = confidentiality::for_case(&user, &legal_case).await?;

    let court_events = super::super::court_events::dossier_section(&user, &legal_case).await?;
    let stall_periods = super::super::case_stall_periods::dossier_section(&user, &legal_case).await?;
    let can_log_expenses = crate::models::CaseExpensePolicy::log(&user, ctx.firm.id).await;
    let can_view_fees = crate::models::FinancePolicy::view(&user, ctx.firm.id).await;
    let can_validate_documents = crate::models::DocumentRequirementPolicy::manage(&user, ctx.firm.id).await;
    let (document_requirements, case_contacts, case_vault_documents) =
        super::super::document_requirements::dossier_section(&user, &legal_case).await?;
    let ai_validation_enabled = crate::services::agent_runtime::effective_erp_ai_enabled(
        laravel::config().section::<crate::config::services::Gemini>(),
        Some(&ctx.firm),
    );
    let can_manage_portal = crate::models::PortalAccessPolicy::manage(&user, ctx.firm.id).await;
    // Court movements (#70): boxed, because this handler's future is already large.
    let process_monitoring = Box::pin(super::super::process_monitoring::dossier_section(
        &user,
        &legal_case,
        &process_config,
        &process_override,
    ))
    .await?;
    let portal_publications = if !legal_case.is_sealed {
        crate::models::Publication::query()
            .filter(
                crate::models::Publication::firm_id.eq(ctx.firm.id)
                    & crate::models::Publication::legal_case_id.eq(Some(legal_case.id)),
            )
            .order_by(crate::models::Publication::availability_date.desc())
            .order_by(crate::models::Publication::id.desc())
            .limit(30)
            .get()
            .await?
            .into_iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "availability_date": p.availability_date,
                    "document_type": p.document_type,
                    "portal_visible": p.portal_visible,
                    "portal_summary": p.portal_summary_encrypted.as_ref().map(|s| s.as_str().to_string()),
                    "portal_summary_approved_at": p.portal_summary_approved_at,
                })
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let portal_enabled = legal_case.portal_enabled;
    let portal_status_summary = legal_case
        .portal_status_summary_encrypted
        .as_ref()
        .map(|s| s.as_str().to_string());
    Ok(inertia::render(
        "Erp/Law/Cases/Show",
        props! {
            firm => ctx.firm,
            can_manage_portal => can_manage_portal,
            portal_enabled => portal_enabled,
            portal_status_summary => portal_status_summary,
            portal_publications => portal_publications,
            confidentiality => confidentiality,
            can_manage => LegalCasePolicy::update(&user, &legal_case).await,
            can_log_expenses => can_log_expenses,
            can_view_fees => can_view_fees,
            can_validate_documents => can_validate_documents,
            ai_validation_enabled => ai_validation_enabled,
            document_expected_kinds => super::super::document_requirements::expected_kind_options(),
            document_requirements => document_requirements,
            case_contacts => case_contacts,
            case_vault_documents => case_vault_documents,
            practice_areas => practice_area_options(),
            legal_case => CaseView::from(legal_case),
            client => client,
            responsible => responsible,
            deadlines => deadlines,
            tasks => tasks,
            activity => activity,
            court_events => court_events,
            stall_periods => stall_periods,
            process_monitoring => process_monitoring,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}
