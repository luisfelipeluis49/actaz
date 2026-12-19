use super::*;

/// An approve or reject decision, ready to be applied to a locked request.
/// The notification texts of one outcome.
struct Wording {
    action: &'static str,
    requester_title: &'static str,
    team_title: &'static str,
    requester_verb: &'static str,
    team_verb: &'static str,
}

const APPROVED: Wording = Wording {
    action: "break_glass.approved",
    requester_title: "Acesso emergencial aprovado",
    team_title: "Acesso emergencial concedido",
    requester_verb: "aprovada",
    team_verb: "aprovou",
};

const REJECTED: Wording = Wording {
    action: "break_glass.rejected",
    requester_title: "Acesso emergencial recusado",
    team_title: "Acesso emergencial recusado",
    requester_verb: "recusada",
    team_verb: "recusou",
};

struct Decision {
    approve: bool,
    expected_revision: i64,
    now: Timestamp,
    expires_at: Option<Timestamp>,
    duration_hours: i64,
    note: Option<String>,
}

impl Decision {
    fn new(input: &DecideBreakGlassInput, approve: bool) -> Self {
        let now = laravel::now().timestamp();
        let duration_hours = input.duration_hours.unwrap_or(24);
        Self {
            approve,
            expected_revision: input.expected_revision,
            now,
            expires_at: approve.then(|| Timestamp::from_second(now.as_second() + duration_hours * 3600).unwrap_or(now)),
            duration_hours,
            note: input
                .note
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_string),
        }
    }
}

pub(super) async fn decide(
    user: User,
    id: i64,
    input: DecideBreakGlassInput,
    approve: bool,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let req = find_request(ctx.firm.id, id).await?;
    user.authorize(BreakGlassRequestPolicy::decide, &req).await?;

    let legal_case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(ctx.firm.id) & LegalCase::id.eq(req.legal_case_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if legal_case.is_sealed {
        return Err(laravel::abort_with(
            403,
            "Acesso emergencial não é permitido para processos em segredo de justiça.",
        ));
    }

    let decision = Decision::new(&input, approve);
    let updated =
        db::transaction(async |_| apply_decision(&user, ctx.firm.id, id, &legal_case, &decision).await).await?;

    let msg = if updated.status == "approved" {
        "Acesso emergencial aprovado."
    } else {
        "Acesso emergencial recusado."
    };
    Ok(Redirect::to("/adm/acesso-emergencial").with("status", msg))
}

async fn mark_decided(locked: &mut BreakGlassRequest, user: &User, decision: &Decision) -> laravel::Result<()> {
    let next_rev = locked.revision + 1;
    let next_status = if decision.approve { "approved" } else { "rejected" };
    update!(locked {
        status: next_status.to_string(),
        decided_by_user_id: Some(user.id),
        decided_at: Some(decision.now),
        decision_note_encrypted: decision.note.clone(),
        expires_at: decision.expires_at,
        revision: next_rev,
        updated_at: decision.now,
    })
    .await?;
    Ok(())
}

async fn apply_decision(
    user: &User,
    firm_id: i64,
    id: i64,
    legal_case: &LegalCase,
    decision: &Decision,
) -> laravel::Result<BreakGlassRequest> {
    let mut locked = lock_request(firm_id, id, decision.expected_revision).await?;
    if locked.status != "pending" {
        return Err(laravel::abort_with(409, "Esta solicitação já foi decidida."));
    }
    mark_decided(&mut locked, user, decision).await?;
    notify_decision(user, firm_id, &locked, legal_case, decision.approve).await?;

    let action = if decision.approve {
        "break_glass.approved"
    } else {
        "break_glass.rejected"
    };
    let hours = decision.approve.then_some(decision.duration_hours);
    let details = json!({
        "legal_case_id": legal_case.id,
        "requester_user_id": locked.requester_user_id,
        "duration_hours": hours,
    });
    record_activity(
        Some(firm_id),
        Some(user.id),
        action,
        Some("BreakGlassRequest"),
        Some(locked.id),
        details,
    )
    .await?;
    Ok(locked)
}

/// Tells the requester and the case team about the decision.
async fn notify_decision(
    user: &User,
    firm_id: i64,
    locked: &BreakGlassRequest,
    legal_case: &LegalCase,
    approve: bool,
) -> laravel::Result<()> {
    let wording = if approve { &APPROVED } else { &REJECTED };
    let Wording {
        action,
        requester_title,
        team_title,
        requester_verb,
        team_verb,
    } = *wording;
    let link = format!("/erp/juridico/cases/{}", legal_case.id);
    let requester_message = format!(
        "Sua solicitação de acesso emergencial ao processo #{} foi {requester_verb}.",
        legal_case.id
    );
    InAppNotification::notify(
        firm_id,
        locked.requester_user_id,
        action,
        requester_title,
        &requester_message,
        Some(&link),
    )
    .await?;
    let team_message = format!(
        "{} {team_verb} acesso emergencial ao processo #{}.",
        user.name, legal_case.id
    );
    notify_case_team(firm_id, legal_case, action, team_title, &team_message, Some(&link)).await
}
