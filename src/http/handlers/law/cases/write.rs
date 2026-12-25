use super::same_number::UnconfirmedNumber;
use super::stale::ensure_current;
use super::*;
use crate::models::case_court::place_facts;
use crate::services::member_handover::RESPONSIBLE_CHANGED;

pub async fn create(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<NewCaseQuery>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::create, ctx.firm.id).await?;

    let suggestion = match (query.oportunidade, query.cliente) {
        (Some(opportunity_id), _) => suggestion_from(&user, ctx.firm.id, opportunity_id).await?,
        (None, Some(contact_id)) => suggestion_for_client(&user, ctx.firm.id, contact_id).await?,
        (None, None) => None,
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
    let team = if !sealed && confidentiality_level == LEVEL_CONFIDENCIAL {
        new_case_team(ctx.firm.id, &input).await?
    } else {
        Vec::new()
    };
    let number = UnconfirmedNumber::of(&input, sealed);
    let attrs = CaseAttributes::resolve(input, ctx.firm.id, None).await?;
    number.check(&user, ctx.firm.id, None).await?;
    let legal_case = db::transaction(async |tx| {
        lock_funnel(tx, ctx.firm.id).await?;
        let legal_case = insert_case(ctx.firm.id, sealed, &confidentiality_level, attrs).await?;
        finish_new_case(&user, ctx.firm.id, &legal_case, sealed).await?;
        if sealed || confidentiality_level == LEVEL_CONFIDENCIAL {
            add_people(user.id, &legal_case, &team).await?;
        }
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

/// The people chosen for the team of a confidential case. Whoever creates the case and its responsible lawyer join too.
async fn new_case_team(firm_id: i64, input: &CaseInput) -> laravel::Result<Vec<i64>> {
    let known = FirmUser::active_with_permission(firm_id, VIEW_CASES_PERMISSION).await?;
    let mut team = input.member_ids.clone();
    team.sort_unstable();
    team.dedup();
    if team.iter().all(|id| known.iter().any(|(known_id, _)| known_id == id)) {
        return Ok(team);
    }
    let mut errors = InvalidInput::new();
    errors.add(
        "member_ids",
        "Escolha só pessoas ativas do escritório que podem ver processos.",
    );
    Err(errors.into())
}

/// Whoever creates the case, its responsible lawyer and the chosen team, each with an entry in the activity log.
async fn add_people(actor_id: i64, legal_case: &LegalCase, team: &[i64]) -> laravel::Result<()> {
    let mut added = legal_case.add_initial_members(actor_id).await?;
    for person in team {
        if CaseMember::add(legal_case.firm_id, legal_case.id, *person, Some(actor_id)).await? {
            added.push(*person);
        }
    }
    log_added(actor_id, legal_case, &added).await
}

async fn insert_case(
    firm_id: i64,
    sealed: bool,
    confidentiality_level: &str,
    attrs: CaseAttributes,
) -> laravel::Result<LegalCase> {
    let stored = attrs.text.unwrap_or_default().stored(firm_id, sealed)?;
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

/// RAG indexing, audit entries and follow-up cleanup for a freshly created case.
async fn finish_new_case(user: &User, firm_id: i64, legal_case: &LegalCase, sealed: bool) -> laravel::Result<()> {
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
        // On the locked row: no other save can end between this check and the commit.
        ensure_current(&legal_case, input.updated_at.as_deref())?;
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
    let sealed = sealed_after(user, &legal_case, input.is_sealed).await?;
    ensure_may_hand_over(user, &legal_case, input.responsible_user_id).await?;
    let number = UnconfirmedNumber::of(&input, sealed);
    let attrs = CaseAttributes::resolve(input, firm_id, Some(&legal_case)).await?;
    number.check(user, firm_id, Some(&legal_case)).await?;
    let before = legal_case.clone();
    apply_attributes(&mut legal_case, attrs, sealed).await?;
    forget_place_if_moved(&before, &mut legal_case).await?;
    reset_portal_on_client_change(firm_id, &before, &mut legal_case).await?;
    ensure_somebody_sees(&before, &legal_case).await?;
    record_seal_changes(firm_id, user_id, &before, &legal_case).await?;
    record_update_activity(firm_id, user_id, &before, &legal_case).await?;
    recompute_retention(tx, &before, &legal_case).await?;
    notify_case_updated(firm_id, &legal_case).await?;
    // Another edit of a case opens nothing: the reminders of a new matter of this client go on (#519).
    if before.contact_id != legal_case.contact_id {
        cancel_contact_follow_ups(firm_id, user_id, &legal_case).await?;
    }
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
    before.contact_id != legal_case.contact_id
        || before.has_unreadable_text() != legal_case.has_unreadable_text()
        || before.text().opposing_party != legal_case.text().opposing_party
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

/// Whether the case is sealed after this save. Sealing puts the person on the allow-list for good, so an emergency
/// access is not enough for it.
async fn sealed_after(user: &User, legal_case: &LegalCase, chosen: bool) -> laravel::Result<bool> {
    if !LegalCasePolicy::manage_sealed(user, legal_case.firm_id).await {
        return Ok(legal_case.is_sealed);
    }
    ensure_not_unsealing(legal_case.is_sealed, chosen)?;
    if chosen && !LegalCasePolicy::has_standing_access(user, legal_case).await {
        let mut errors = InvalidInput::new();
        errors.add(
            "is_sealed",
            "Seu acesso a este processo é emergencial. Peça a alguém da equipe para colocá-lo em segredo de justiça.",
        );
        return Err(errors.into());
    }
    Ok(chosen)
}

/// Taking away the responsible lawyer of a confidential case may not leave it without anybody. The row is locked by the
/// update before this, so a removal from the team at the same time waits.
async fn ensure_somebody_sees(before: &LegalCase, legal_case: &LegalCase) -> laravel::Result<()> {
    let restricted = !legal_case.is_sealed && legal_case.confidentiality_level == LEVEL_CONFIDENCIAL;
    if !restricted || before.responsible_user_id == legal_case.responsible_user_id {
        return Ok(());
    }
    if !CaseMember::with_access(legal_case).await?.is_empty() {
        return Ok(());
    }
    let mut errors = InvalidInput::new();
    errors.add("responsible_user_id", NOBODY_LEFT);
    Err(errors.into())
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

/// The responsible lawyer always sees the case, so whoever has emergency access only for a few hours may not choose
/// them: that would make the access permanent.
async fn ensure_may_hand_over(user: &User, legal_case: &LegalCase, chosen: Option<i64>) -> laravel::Result<()> {
    if legal_case.responsible_user_id == chosen || LegalCasePolicy::has_standing_access(user, legal_case).await {
        return Ok(());
    }
    let mut errors = InvalidInput::new();
    errors.add(
        "responsible_user_id",
        "Seu acesso a este processo é emergencial. Peça a alguém da equipe para trocar o responsável.",
    );
    Err(errors.into())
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
    match attrs.text {
        Some(text) => legal_case.write_text(text, sealed).await,
        None => Ok(()),
    }
}

/// The answer to "where does this case run?" was given for the place the case had then (#519). In another one the
/// comarca written on the case decides again, or the next deadline asks. An appeal takes the case out of its comarca also
/// when only the phase or the organ says so.
async fn forget_place_if_moved(before: &LegalCase, legal_case: &mut LegalCase) -> laravel::Result<()> {
    if legal_case.calendar_ref.is_some() && place_facts(before) != place_facts(legal_case) {
        update!(legal_case { calendar_ref: None }).await?;
    }
    Ok(())
}

/// A new client invalidates the portal setup: it is switched off until the lawyer re-enables it, and nothing published
/// for the former client stays for the new one.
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
    legal_case.portal_status_summary_encrypted = LenientEncrypted::default();
    // The explanations first, as in an approval: one that ends before this is undone here, a later one gets a 409.
    crate::services::case_act_explanations::hide_after_client_change(firm_id, legal_case.id).await?;
    crate::services::portal::disable_for_sealed_case(firm_id, legal_case.id).await?;
    if let Some(former_client) = before.contact_id {
        crate::services::portal::withdraw_notice_without_requests(firm_id, former_client).await?;
    }
    Ok(())
}

async fn record_seal_changes(
    firm_id: i64,
    user_id: i64,
    before: &LegalCase,
    legal_case: &LegalCase,
) -> laravel::Result<()> {
    let sealed = legal_case.is_sealed;
    if sealed && !before.is_sealed {
        let added = legal_case.add_initial_members(user_id).await?;
        log_added(user_id, legal_case, &added).await?;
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
    record_responsible_change(user_id, before, legal_case).await?;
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

/// The responsible lawyer always sees a confidential case, so a change of them is a change of access.
async fn record_responsible_change(user_id: i64, before: &LegalCase, legal_case: &LegalCase) -> laravel::Result<()> {
    if before.responsible_user_id == legal_case.responsible_user_id {
        return Ok(());
    }
    record_activity(
        Some(legal_case.firm_id),
        Some(user_id),
        RESPONSIBLE_CHANGED,
        Some(SUBJECT_TYPE),
        Some(legal_case.id),
        json!({ "from": before.responsible_user_id, "to": legal_case.responsible_user_id }),
    )
    .await?;
    Ok(())
}
