use super::*;

pub(super) async fn render_form(
    user: &User,
    ctx: &FirmContext,
    legal_case: Option<LegalCase>,
    suggestion: Option<CaseSuggestion>,
) -> laravel::Result<Page> {
    let clients = db::table("contacts")
        .select(["id", "name"])
        .filter(Contact::firm_id.eq(ctx.firm.id))
        .order_by(Contact::name.asc())
        .order_by(Contact::id.asc())
        .get::<PersonSummary>()
        .await?;

    let members = form_members(ctx.firm.id, legal_case.as_ref()).await?;
    Ok(inertia::render(
        "Erp/Law/Cases/Form",
        props! {
            firm => ctx.firm.clone(),
            legal_case => legal_case.map(CaseView::for_form),
            suggestion => suggestion,
            clients => clients,
            members => members,
            practice_areas => practice_area_options(),
            client_polos => CLIENT_POLOS,
            can_manage_sealed => LegalCasePolicy::manage_sealed(user, ctx.firm.id).await,
            default_level => FirmSecurityPolicy::default_case_level(ctx.firm.id).await?,
            team_candidates => team_candidates(user, ctx.firm.id).await?,
        },
    )
    .without_ssr())
}

/// The active members, and the stored responsible member of the case even when they left since.
async fn form_members(firm_id: i64, legal_case: Option<&LegalCase>) -> laravel::Result<Vec<PersonSummary>> {
    let mut members = firm_members(firm_id).await?;
    if let Some(current) = legal_case.and_then(|c| c.responsible_user_id)
        && !members.iter().any(|m| m.id == current)
        && let Some(user) = User::find(current).await?
    {
        members.push(PersonSummary {
            id: user.id,
            name: format!("{} (inativo)", user.name),
        });
    }
    Ok(members)
}

/// Whom a new confidential case may be shared with. Whoever creates it is on the team anyway.
async fn team_candidates(user: &User, firm_id: i64) -> laravel::Result<Vec<PersonSummary>> {
    Ok(FirmUser::active_with_permission(firm_id, VIEW_CASES_PERMISSION)
        .await?
        .into_iter()
        .filter(|(id, _)| *id != user.id)
        .map(|(id, name)| PersonSummary { id, name })
        .collect())
}

/// The client whose page the person comes from. A lead has no case yet: winning its opportunity runs the conflict check.
pub(super) async fn suggestion_for_client(
    user: &User,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Option<CaseSuggestion>> {
    let contact = find_contact(firm_id, contact_id).await?;
    user.authorize(ContactPolicy::view, &contact).await?;
    let is_client = contact.contact_type == "client" && contact.anonymized_at.is_none();
    Ok(is_client.then_some(CaseSuggestion {
        contact_id,
        practice_area: None,
    }))
}

/// The client and the area of a won opportunity, for the form of a new case. Winning runs the conflict check, so an open
/// opportunity suggests nothing.
pub(super) async fn suggestion_from(
    user: &User,
    firm_id: i64,
    opportunity_id: i64,
) -> laravel::Result<Option<CaseSuggestion>> {
    user.authorize(OpportunityPolicy::view_any, firm_id).await?;
    let opportunity = find_opportunity(firm_id, opportunity_id).await?;
    Ok((opportunity.status == "won").then(|| CaseSuggestion {
        contact_id: opportunity.contact_id,
        practice_area: opportunity.case_area(),
    }))
}

/// Active members of the firm, for the responsible lawyer select and filter.
pub(super) async fn firm_members(firm_id: i64) -> laravel::Result<Vec<PersonSummary>> {
    let user_ids = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::active.eq(true))
        .select_column(FirmUser::user_id);

    Ok(User::query()
        .filter(User::id.is_in(user_ids))
        .order_by(User::name.asc())
        .get()
        .await?
        .into_iter()
        .map(|u| PersonSummary { id: u.id, name: u.name })
        .collect())
}

pub(super) async fn user_names(ids: impl Iterator<Item = i64>) -> laravel::Result<HashMap<i64, String>> {
    let ids: Vec<i64> = ids.collect();
    Ok(User::query()
        .filter(User::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|u| (u.id, u.name))
        .collect())
}

pub(super) fn practice_area_options() -> Vec<SelectOption> {
    PRACTICE_AREAS
        .iter()
        .map(|(slug, title)| SelectOption {
            value: slug.to_string(),
            label: title.to_string(),
        })
        .collect()
}

/// Names of changed fields, comparing the real text (decrypted for sealed cases). Never values (#28).
pub(super) fn changed_fields(before: &LegalCase, after: &LegalCase) -> Vec<&'static str> {
    let (old, new) = (before.text(), after.text());
    let mut changed = Vec::new();
    let mut check = |name: &'static str, differs: bool| {
        if differs {
            changed.push(name);
        }
    };

    check("case_type", before.case_type != after.case_type);
    check("title", old.title != new.title);
    check("status", before.status != after.status);
    check("case_number", old.case_number != new.case_number);
    check("court", before.court != after.court);
    check("court_unit", before.court_unit != after.court_unit);
    check("district", before.district != after.district);
    check("state", before.state != after.state);
    check("instance", before.instance != after.instance);
    check("phase", before.phase != after.phase);
    check("practice_area", before.practice_area != after.practice_area);
    check("client_polo", before.client_polo != after.client_polo);
    check("subject", old.subject != new.subject);
    check("opposing_party", old.opposing_party != new.opposing_party);
    check("cause_value_cents", before.cause_value_cents != after.cause_value_cents);
    check("opened_on", before.opened_on != after.opened_on);
    check("closed_on", before.closed_on != after.closed_on);
    check("description", old.description != new.description);
    check("contact_id", before.contact_id != after.contact_id);
    check(
        "responsible_user_id",
        before.responsible_user_id != after.responsible_user_id,
    );

    changed
}

pub(super) async fn log_sealing(firm_id: i64, user_id: i64, case_id: i64, sealed: bool) -> laravel::Result<()> {
    let action = if sealed {
        "legal_case.sealed"
    } else {
        "legal_case.unsealed"
    };
    record_activity(
        Some(firm_id),
        Some(user_id),
        action,
        Some(SUBJECT_TYPE),
        Some(case_id),
        json!({}),
    )
    .await?;
    Ok(())
}

pub(super) fn show_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}")
}
