use super::*;

pub async fn create(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<NewCaseQuery>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::create, ctx.firm.id).await?;

    let suggestion = match query.oportunidade {
        Some(opportunity_id) => suggestion_from(&user, ctx.firm.id, opportunity_id).await?,
        None => None,
    };
    render_form(&user, &ctx, None, suggestion).await
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CaseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::create, ctx.firm.id).await?;

    let (sealed, confidentiality_level) = new_case_level(&user, ctx.firm.id, &input).await?;
    let attrs = CaseAttributes::resolve(input, ctx.firm.id, None).await?;
    let legal_case = db::transaction(async |tx| {
        lock_funnel(tx, ctx.firm.id).await?;
        let legal_case = insert_case(ctx.firm.id, sealed, &confidentiality_level, attrs).await?;
        finish_new_case(&user, ctx.firm.id, &legal_case, sealed, &confidentiality_level).await?;
        // The case is saved whatever the check finds: the warning stands in the dossier until somebody clears it.
        Box::pin(crm_conflicts::check_case(&legal_case, &user)).await?;
        Ok(legal_case)
    })
    .await?;

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Caso cadastrado com sucesso."))
}

/// Whether the new case is sealed and its confidentiality level, given the user's rights and the firm default.
async fn new_case_level(user: &User, firm_id: i64, input: &CaseInput) -> laravel::Result<(bool, String)> {
    let can_seal = LegalCasePolicy::manage_sealed(user, firm_id).await;
    let requested_level = input.confidentiality_level.clone();
    let sealed = can_seal && (input.is_sealed || requested_level.as_deref() == Some(LEVEL_SIGILOSO));
    let level = if sealed {
        LEVEL_SIGILOSO.to_string()
    } else if let Some(level) = requested_level.filter(|l| l == LEVEL_NORMAL || l == LEVEL_CONFIDENCIAL) {
        level
    } else {
        FirmSecurityPolicy::default_case_level(firm_id).await?
    };
    Ok((sealed, level))
}

async fn insert_case(
    firm_id: i64,
    sealed: bool,
    confidentiality_level: &str,
    attrs: CaseAttributes,
) -> laravel::Result<LegalCase> {
    let stored = attrs.text.stored(firm_id, sealed)?;
    create!(LegalCase {
        firm_id: firm_id,
        is_sealed: sealed,
        confidentiality_level: confidentiality_level.to_string(),
        sealed_text: stored.sealed_text,
        case_type: attrs.case_type,
        title: stored.title,
        status: attrs.status,
        case_number: stored.case_number,
        court: attrs.court,
        court_unit: attrs.court_unit,
        district: attrs.district,
        state: attrs.state,
        instance: attrs.instance,
        phase: attrs.phase,
        practice_area: attrs.practice_area,
        client_polo: attrs.client_polo,
        subject: stored.subject,
        opposing_party: stored.opposing_party,
        cause_value_cents: attrs.cause_value_cents,
        opened_on: attrs.opened_on,
        closed_on: attrs.closed_on,
        description: stored.description,
        contact_id: attrs.contact_id,
        responsible_user_id: attrs.responsible_user_id,
        case_number_index: stored.case_number_index,
    })
    .await
}

/// Members, RAG indexing, audit entries and follow-up cleanup for a freshly created case.
async fn finish_new_case(
    user: &User,
    firm_id: i64,
    legal_case: &LegalCase,
    sealed: bool,
    confidentiality_level: &str,
) -> laravel::Result<()> {
    if sealed || confidentiality_level == LEVEL_CONFIDENCIAL {
        legal_case.add_initial_members(user.id).await?;
    }
    if !sealed {
        let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
            firm_id,
            source_type: crate::models::rag_chunk::SOURCE_LEGAL_CASE.to_string(),
            source_id: legal_case.id,
        })
        .await;
    }
    crate::services::webhooks_outbound::enqueue_event(firm_id, "case.created", "legal_case", legal_case.id, sealed)
        .await?;
    record_activity(
        Some(firm_id),
        Some(user.id),
        "legal_case.created",
        Some(SUBJECT_TYPE),
        Some(legal_case.id),
        json!({ "case_type": legal_case.case_type, "status": legal_case.status }),
    )
    .await?;
    if sealed {
        log_sealing(firm_id, user.id, legal_case.id, true).await?;
    }
    cancel_contact_follow_ups(firm_id, user.id, legal_case).await
}

async fn cancel_contact_follow_ups(firm_id: i64, user_id: i64, legal_case: &LegalCase) -> laravel::Result<()> {
    if let Some(contact_id) = legal_case.contact_id {
        follow_ups::cancel_open(firm_id, Scope::Contact(contact_id), CANCEL_CASE_OPENED, Some(user_id)).await?;
    }
    Ok(())
}

pub async fn edit(Authenticated(user): Authenticated<User>, Params(case_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_CASE_EDIT).await?;
    if !legal_case.is_sealed && legal_case.confidentiality_level == LEVEL_CONFIDENCIAL {
        ConfidentialAccessLog::record_case_open(ctx.firm.id, legal_case.id, user.id, Some("case_edit")).await?;
    }

    render_form(&user, &ctx, Some(legal_case), None).await
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<CaseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    db::transaction(async |tx| {
        let legal_case = lock_case(tx, &user, firm_id, case_id).await?;
        Box::pin(save_update(tx, &user, legal_case, input)).await
    })
    .await?;

    Ok(Redirect::to(show_path(case_id)).with("status", "Caso atualizado com sucesso."))
}

/// The case as it is now, held until the commit. An edit that read it before the lock would compare with the parties of
/// another edit, and leave a conflict status that belongs to neither (#519).
async fn lock_case(
    tx: &mut db::Transaction<'_>,
    user: &User,
    firm_id: i64,
    case_id: i64,
) -> laravel::Result<LegalCase> {
    lock_funnel(tx, firm_id).await?;
    tx.query("SELECT id FROM legal_cases WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(case_id)
        .scalar::<i64>()
        .await?;
    let legal_case = LegalCase::find_visible(user.id, firm_id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;
    Ok(legal_case)
}

async fn save_update(
    tx: &mut db::Transaction<'_>,
    user: &User,
    mut legal_case: LegalCase,
    input: CaseInput,
) -> laravel::Result<()> {
    let (firm_id, user_id) = (legal_case.firm_id, user.id);
    let sealed = if LegalCasePolicy::manage_sealed(user, firm_id).await {
        input.is_sealed
    } else {
        legal_case.is_sealed
    };
    ensure_not_unsealing(legal_case.is_sealed, sealed)?;
    let attrs = CaseAttributes::resolve(input, firm_id, legal_case.responsible_user_id).await?;
    let before = legal_case.clone();
    apply_attributes(&mut legal_case, attrs, sealed).await?;
    reset_portal_on_client_change(firm_id, &before, &mut legal_case).await?;
    record_seal_changes(firm_id, user_id, &before, &legal_case).await?;
    record_update_activity(firm_id, user_id, &before, &legal_case).await?;
    recompute_retention(tx, &before, &legal_case).await?;
    notify_case_updated(firm_id, &legal_case).await?;
    cancel_contact_follow_ups(firm_id, user_id, &legal_case).await?;
    if names_other_people(&before, &legal_case) {
        Box::pin(crm_conflicts::check_case(&legal_case, user)).await?;
    }
    Ok(())
}

/// The retention of the documents counts from the day the case was closed.
async fn recompute_retention(
    tx: &mut db::Transaction<'_>,
    before: &LegalCase,
    legal_case: &LegalCase,
) -> laravel::Result<()> {
    let (status, closed_on) = (&legal_case.status, legal_case.closed_on);
    if before.status == *status && before.closed_on == closed_on {
        return Ok(());
    }
    let (firm_id, id) = (legal_case.firm_id, legal_case.id);
    crate::services::ged::recompute_case_documents_retention_in(tx, firm_id, id, status, closed_on).await?;
    Ok(())
}

/// Whether the client or the opposing party changed: only then can the conflicts be others.
fn names_other_people(before: &LegalCase, legal_case: &LegalCase) -> bool {
    before.contact_id != legal_case.contact_id || before.text().opposing_party != legal_case.text().opposing_party
}

async fn notify_case_updated(firm_id: i64, legal_case: &LegalCase) -> laravel::Result<()> {
    crate::services::webhooks_outbound::enqueue_event(
        firm_id,
        "case.updated",
        "legal_case",
        legal_case.id,
        legal_case.is_sealed,
    )
    .await?;
    Ok(())
}

/// Lifting the secrecy has its own two-step flow (#105, #81 F6): record the decision, then confirm the release.
fn ensure_not_unsealing(was_sealed: bool, sealed: bool) -> laravel::Result<()> {
    if was_sealed && !sealed {
        let mut errors = InvalidInput::new();
        errors.add(
            "is_sealed".to_string(),
            "Para retirar o sigilo, registre o levantamento no painel “Sigilo e credenciais” do processo.".to_string(),
        );
        return Err(errors.into());
    }
    Ok(())
}

async fn apply_attributes(legal_case: &mut LegalCase, attrs: CaseAttributes, sealed: bool) -> laravel::Result<()> {
    update!(legal_case {
        case_type: attrs.case_type,
        status: attrs.status,
        court: attrs.court,
        court_unit: attrs.court_unit,
        district: attrs.district,
        state: attrs.state,
        instance: attrs.instance,
        phase: attrs.phase,
        practice_area: attrs.practice_area,
        client_polo: attrs.client_polo,
        cause_value_cents: attrs.cause_value_cents,
        opened_on: attrs.opened_on,
        closed_on: attrs.closed_on,
        contact_id: attrs.contact_id,
        responsible_user_id: attrs.responsible_user_id,
    })
    .await?;
    legal_case.write_text(attrs.text, sealed).await
}

/// A new client invalidates the portal setup: it is switched off until the lawyer re-enables it.
async fn reset_portal_on_client_change(
    firm_id: i64,
    before: &LegalCase,
    legal_case: &mut LegalCase,
) -> laravel::Result<()> {
    if before.contact_id == legal_case.contact_id {
        return Ok(());
    }
    db::query!(
        "UPDATE legal_cases
         SET portal_enabled = false, portal_status_summary_encrypted = NULL
         WHERE firm_id = {firm_id} AND id = {legal_case.id}"
    )
    .update()
    .await?;
    legal_case.portal_enabled = false;
    legal_case.portal_status_summary_encrypted = None;
    crate::services::portal::disable_for_sealed_case(firm_id, legal_case.id).await
}

async fn record_seal_changes(
    firm_id: i64,
    user_id: i64,
    before: &LegalCase,
    legal_case: &LegalCase,
) -> laravel::Result<()> {
    let sealed = legal_case.is_sealed;
    if sealed && !before.is_sealed {
        legal_case.add_initial_members(user_id).await?;
    }
    if sealed != before.is_sealed {
        log_sealing(firm_id, user_id, legal_case.id, sealed).await?;
    }
    // Unsealing turned strict secrecy off (#99, `LegalCase::write_text`).
    if before.strict_seal && !legal_case.strict_seal {
        super::super::strict_seals::log_strict_seal(firm_id, user_id, legal_case.id, false).await?;
    }
    Ok(())
}

async fn record_update_activity(
    firm_id: i64,
    user_id: i64,
    before: &LegalCase,
    legal_case: &LegalCase,
) -> laravel::Result<()> {
    let changed = changed_fields(before, legal_case);
    if !changed.is_empty() {
        record_activity(
            Some(firm_id),
            Some(user_id),
            "legal_case.updated",
            Some(SUBJECT_TYPE),
            Some(legal_case.id),
            json!({ "fields": changed }),
        )
        .await?;
    }
    if before.status != legal_case.status {
        record_activity(
            Some(firm_id),
            Some(user_id),
            "legal_case.status_changed",
            Some(SUBJECT_TYPE),
            Some(legal_case.id),
            json!({ "from": before.status, "to": legal_case.status }),
        )
        .await?;
    }
    Ok(())
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateCaseConfidentialityInput {
    #[validate(required, one_of(["normal", "confidencial"]))]
    pub confidentiality_level: String,
    #[validate(max_length(500))]
    pub reason: Option<String>,
}

pub async fn update_confidentiality(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<UpdateCaseConfidentialityInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    ensure_not_sealed(&legal_case)?;

    let current = legal_case.confidentiality_level.clone();
    let target = input.confidentiality_level.clone();
    if current == target {
        return Ok(Redirect::to(show_path(legal_case.id)));
    }
    let reason = required_reduction_reason(&current, &target, input.reason.as_deref())?;

    let change = json!({ "from": current, "to": target, "reason": reason });
    save_confidentiality(&user, ctx.firm.id, &mut legal_case, &target, change).await?;

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Nível de confidencialidade atualizado."))
}

fn ensure_not_sealed(legal_case: &LegalCase) -> laravel::Result<()> {
    if legal_case.is_sealed {
        let mut errors = InvalidInput::new();
        errors.add(
            "confidentiality_level".to_string(),
            "Para alterar o sigilo de um processo em segredo de justiça, use o fluxo de levantamento de sigilo."
                .to_string(),
        );
        return Err(errors.into());
    }
    Ok(())
}

async fn save_confidentiality(
    user: &User,
    firm_id: i64,
    legal_case: &mut LegalCase,
    target: &str,
    change: serde_json::Value,
) -> laravel::Result<()> {
    db::transaction(async |_| {
        update!(legal_case {
            confidentiality_level: target.to_string(),
        })
        .await?;
        if target == LEVEL_CONFIDENCIAL {
            legal_case.add_initial_members(user.id).await?;
        }
        if target != LEVEL_NORMAL {
            Box::pin(crate::services::case_act_explanations::revoke_for_sealed_case(
                firm_id,
                legal_case.id,
            ))
            .await?;
            Box::pin(crate::services::portal::disable_for_sealed_case(firm_id, legal_case.id)).await?;
        }
        let activity = "legal_case.confidentiality_changed";
        record_activity(
            Some(firm_id),
            Some(user.id),
            activity,
            Some(SUBJECT_TYPE),
            Some(legal_case.id),
            change,
        )
        .await?;
        Ok(())
    })
    .await
}

/// The trimmed reason; lowering the level requires one.
fn required_reduction_reason(current: &str, target: &str, reason: Option<&str>) -> laravel::Result<Option<String>> {
    let reason = reason.map(str::trim).filter(|r| !r.is_empty()).map(str::to_string);
    if level_rank(target) < level_rank(current) && reason.is_none() {
        let mut errors = InvalidInput::new();
        errors.add(
            "reason".to_string(),
            "Informe o motivo para reduzir o nível de confidencialidade.".to_string(),
        );
        return Err(errors.into());
    }
    Ok(reason)
}
