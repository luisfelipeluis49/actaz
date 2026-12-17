use super::*;

pub async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::create, ctx.firm.id).await?;

    render_form(&user, &ctx, None).await
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CaseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(LegalCasePolicy::create, ctx.firm.id).await?;

    let can_seal = LegalCasePolicy::manage_sealed(&user, ctx.firm.id).await;
    let requested_level = input.confidentiality_level.clone();
    let sealed = can_seal && (input.is_sealed || requested_level.as_deref() == Some(LEVEL_SIGILOSO));
    let confidentiality_level = if sealed {
        LEVEL_SIGILOSO.to_string()
    } else if let Some(level) = requested_level.filter(|l| l == LEVEL_NORMAL || l == LEVEL_CONFIDENCIAL) {
        level
    } else {
        FirmSecurityPolicy::default_case_level(ctx.firm.id).await?
    };
    let attrs = CaseAttributes::resolve(input, ctx.firm.id, None).await?;
    let stored = attrs.text.stored(ctx.firm.id, sealed)?;
    let legal_case = db::transaction(async |_| {
        let legal_case = create!(LegalCase {
            firm_id: ctx.firm.id,
            is_sealed: sealed,
            confidentiality_level: confidentiality_level.clone(),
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
        .await?;
        if sealed || confidentiality_level == LEVEL_CONFIDENCIAL {
            legal_case.add_initial_members(user.id).await?;
        }
        if !sealed {
            let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
                firm_id: ctx.firm.id,
                source_type: crate::models::rag_chunk::SOURCE_LEGAL_CASE.to_string(),
                source_id: legal_case.id,
            })
            .await;
        }

        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "legal_case.created",
            Some(SUBJECT_TYPE),
            Some(legal_case.id),
            json!({ "case_type": legal_case.case_type, "status": legal_case.status }),
        )
        .await?;
        if sealed {
            log_sealing(ctx.firm.id, user.id, legal_case.id, true).await?;
        }
        if let Some(contact_id) = legal_case.contact_id {
            follow_ups::cancel_open(
                ctx.firm.id,
                Scope::Contact(contact_id),
                CANCEL_CASE_OPENED,
                Some(user.id),
            )
            .await?;
        }
        Ok(legal_case)
    })
    .await?;

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Caso cadastrado com sucesso."))
}

pub async fn edit(Authenticated(user): Authenticated<User>, Params(case_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;
    SealedCaseView::record(user.id, &legal_case, SURFACE_CASE_EDIT).await?;
    if !legal_case.is_sealed && legal_case.confidentiality_level == LEVEL_CONFIDENCIAL {
        ConfidentialAccessLog::record_case_open(ctx.firm.id, legal_case.id, user.id, Some("case_edit")).await?;
    }

    render_form(&user, &ctx, Some(legal_case)).await
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<CaseInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    let can_seal = LegalCasePolicy::manage_sealed(&user, ctx.firm.id).await;
    let sealed = if can_seal {
        input.is_sealed
    } else {
        legal_case.is_sealed
    };
    // Lifting the secrecy has its own two-step flow (#105, #81 F6): record the decision, then confirm the release.
    if legal_case.is_sealed && !sealed {
        let mut errors = InvalidInput::new();
        errors.add(
            "is_sealed".to_string(),
            "Para retirar o sigilo, registre o levantamento no painel “Sigilo e credenciais” do processo.".to_string(),
        );
        return Err(errors.into());
    }
    let attrs = CaseAttributes::resolve(input, ctx.firm.id, legal_case.responsible_user_id).await?;
    let before = legal_case.clone();
    db::transaction(async |tx| {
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
            cause_value_cents: attrs.cause_value_cents,
            opened_on: attrs.opened_on,
            closed_on: attrs.closed_on,
            contact_id: attrs.contact_id,
            responsible_user_id: attrs.responsible_user_id,
        })
        .await?;
        legal_case.write_text(attrs.text, sealed).await?;
        if before.contact_id != legal_case.contact_id {
            db::query!(
                "UPDATE legal_cases
                 SET portal_enabled = false, portal_status_summary_encrypted = NULL
                 WHERE firm_id = {ctx.firm.id} AND id = {legal_case.id}"
            )
            .update()
            .await?;
            legal_case.portal_enabled = false;
            legal_case.portal_status_summary_encrypted = None;
            crate::services::portal::disable_for_sealed_case(ctx.firm.id, legal_case.id).await?;
        }
        if sealed && !before.is_sealed {
            legal_case.add_initial_members(user.id).await?;
        }
        if sealed != before.is_sealed {
            log_sealing(ctx.firm.id, user.id, legal_case.id, sealed).await?;
        }
        // Unsealing turned strict secrecy off (#99, `LegalCase::write_text`).
        if before.strict_seal && !legal_case.strict_seal {
            super::super::strict_seals::log_strict_seal(ctx.firm.id, user.id, legal_case.id, false).await?;
        }

        let changed = changed_fields(&before, &legal_case);
        if !changed.is_empty() {
            record_activity(
                Some(ctx.firm.id),
                Some(user.id),
                "legal_case.updated",
                Some(SUBJECT_TYPE),
                Some(legal_case.id),
                json!({ "fields": changed }),
            )
            .await?;
        }
        if before.status != legal_case.status {
            record_activity(
                Some(ctx.firm.id),
                Some(user.id),
                "legal_case.status_changed",
                Some(SUBJECT_TYPE),
                Some(legal_case.id),
                json!({ "from": before.status, "to": legal_case.status }),
            )
            .await?;
        }
        if before.status != legal_case.status || before.closed_on != legal_case.closed_on {
            crate::services::ged::recompute_case_documents_retention_in(
                tx,
                ctx.firm.id,
                legal_case.id,
                &legal_case.status,
                legal_case.closed_on,
            )
            .await?;
        }
        if let Some(contact_id) = legal_case.contact_id {
            follow_ups::cancel_open(
                ctx.firm.id,
                Scope::Contact(contact_id),
                CANCEL_CASE_OPENED,
                Some(user.id),
            )
            .await?;
        }
        Ok(())
    })
    .await?;

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Caso atualizado com sucesso."))
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateCaseConfidentialityInput {
    #[validate(required, one_of("normal", "confidencial"))]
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

    if legal_case.is_sealed {
        let mut errors = InvalidInput::new();
        errors.add(
            "confidentiality_level".to_string(),
            "Para alterar o sigilo de um processo em segredo de justiça, use o fluxo de levantamento de sigilo."
                .to_string(),
        );
        return Err(errors.into());
    }

    let current = legal_case.confidentiality_level.clone();
    let target = input.confidentiality_level.clone();
    if current == target {
        return Ok(Redirect::to(show_path(legal_case.id)));
    }

    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_string);

    if level_rank(&target) < level_rank(&current) && reason.is_none() {
        let mut errors = InvalidInput::new();
        errors.add(
            "reason".to_string(),
            "Informe o motivo para reduzir o nível de confidencialidade.".to_string(),
        );
        return Err(errors.into());
    }

    db::transaction(async |_| {
        update!(legal_case {
            confidentiality_level: target.clone(),
        })
        .await?;
        if target == LEVEL_CONFIDENCIAL {
            legal_case.add_initial_members(user.id).await?;
        }
        record_activity(
            Some(ctx.firm.id),
            Some(user.id),
            "legal_case.confidentiality_changed",
            Some(SUBJECT_TYPE),
            Some(legal_case.id),
            json!({
                "from": current,
                "to": target,
                "reason": reason,
            }),
        )
        .await?;
        Ok(())
    })
    .await?;

    Ok(Redirect::to(show_path(legal_case.id)).with("status", "Nível de confidencialidade atualizado."))
}
