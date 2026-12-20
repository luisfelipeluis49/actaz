use super::*;

pub(super) async fn render_form(
    user: &User,
    ctx: &FirmContext,
    legal_case: Option<LegalCase>,
) -> laravel::Result<Page> {
    let clients = db::table("contacts")
        .select(["id", "name"])
        .filter(Contact::firm_id.eq(ctx.firm.id))
        .order_by(Contact::name.asc())
        .order_by(Contact::id.asc())
        .get::<PersonSummary>()
        .await?;

    let mut members = firm_members(ctx.firm.id).await?;
    if let Some(current) = legal_case.as_ref().and_then(|c| c.responsible_user_id)
        && !members.iter().any(|m| m.id == current)
        && let Some(user) = User::find(current).await?
    {
        members.push(PersonSummary {
            id: user.id,
            name: format!("{} (inativo)", user.name),
        });
    }

    Ok(inertia::render(
        "Erp/Law/Cases/Form",
        props! {
            firm => ctx.firm.clone(),
            legal_case => legal_case.map(CaseView::from),
            clients => clients,
            members => members,
            practice_areas => practice_area_options(),
            client_polos => CLIENT_POLOS,
            can_manage_sealed => LegalCasePolicy::manage_sealed(user, ctx.firm.id).await,
        },
    )
    .without_ssr())
}

/// Text search on the plain columns. A sealed case's text is ciphertext, so it matches only through the exact
/// CNJ number's blind index (and its client's name).
pub(super) fn search_condition(firm_id: i64, term: &str) -> laravel::Result<laravel::db::Condition> {
    let matching_clients = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.contains(term))
        .select_column(Contact::id);

    let plain_text =
        LegalCase::title.contains(term) | LegalCase::case_number.contains(term) | LegalCase::subject.contains(term);
    let mut condition = (LegalCase::is_sealed.eq(false) & plain_text) | LegalCase::contact_id.is_in(matching_clients);
    if let Ok(number) = CnjNumber::parse(term) {
        condition |= LegalCase::case_number.eq(number.to_string());
        condition |= LegalCase::case_number_index.eq(cnj_index(firm_id, &number)?);
    }

    Ok(condition)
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

pub(super) async fn contact_names(
    firm_id: i64,
    ids: impl Iterator<Item = i64>,
) -> laravel::Result<HashMap<i64, String>> {
    let ids: Vec<i64> = ids.collect();
    Ok(db::table("contacts")
        .select(["id", "name"])
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.is_in(ids))
        .get::<PersonSummary>()
        .await?
        .into_iter()
        .map(|c| (c.id, c.name))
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
