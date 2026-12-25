use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::intake_checklist::IntakeChecklistPolicy;
use crate::models::intake_checklist_template::{IntakeChecklistTemplate, IntakeChecklistTemplatePolicy};
use crate::models::opportunity::PRACTICE_AREAS;
use crate::models::{User, record_activity};
use crate::services::crm_funnel::{field_error, find_opportunity};

const TEMPLATES: &str = "/erp/crm/checklist-templates";

pub fn routes(route: &mut Router) {
    route.get(TEMPLATES, index);
    route.post(TEMPLATES, store);
    route.patch("/erp/crm/checklist-templates/{id}", update);
    route.post(
        "/erp/crm/opportunities/{opportunity_id}/checklists/{template_id}",
        apply,
    );
    route.patch("/erp/crm/checklist-items/{id}", update_item);
}

#[derive(db::FromRow, Serialize)]
struct Template {
    id: i64,
    name: String,
    practice_area: Option<String>,
    items: Value,
}

#[derive(db::FromRow, Serialize)]
pub(super) struct TemplateOption {
    id: i64,
    name: String,
    practice_area: Option<String>,
}

#[derive(db::FromRow, Serialize)]
pub(super) struct Checklist {
    id: i64,
    opportunity_id: i64,
    name: String,
    items: Value,
}

pub(super) async fn template_options(firm_id: i64) -> laravel::Result<Vec<TemplateOption>> {
    query!(
        "SELECT id, name, practice_area FROM intake_checklist_templates
        WHERE firm_id = {firm_id} ORDER BY name, id"
    )
    .select_as::<TemplateOption>()
    .await
}

pub(super) async fn for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<Checklist>> {
    query!(
        "SELECT checklist.id, checklist.opportunity_id, checklist.name,
        jsonb_agg(jsonb_build_object(
            'id', item.id, 'label', item.label, 'required', item.required, 'kind', item.kind,
            'status', item.status, 'waiver_reason', item.waiver_reason,
            'status_at', item.status_at, 'status_by', users.name
        ) ORDER BY item.position) AS items
        FROM intake_checklists AS checklist
        JOIN intake_checklist_items AS item ON item.firm_id = checklist.firm_id AND item.checklist_id = checklist.id
        JOIN firm_user AS member ON member.firm_id = item.firm_id AND member.id = item.status_member_id
        JOIN users ON users.id = member.user_id
        WHERE checklist.firm_id = {firm_id} AND checklist.contact_id = {contact_id}
        GROUP BY checklist.id
        ORDER BY checklist.id"
    )
    .select_as::<Checklist>()
    .await
}

#[derive(db::FromRow, Serialize)]
pub(super) struct PendingItem {
    id: i64,
    checklist: String,
    label: String,
}

pub(super) async fn required_pending(firm_id: i64, opportunity_id: i64) -> laravel::Result<Vec<PendingItem>> {
    query!(
        "SELECT item.id, checklist.name AS checklist, item.label
        FROM intake_checklists AS checklist
        JOIN intake_checklist_items AS item ON item.firm_id = checklist.firm_id AND item.checklist_id = checklist.id
        WHERE checklist.firm_id = {firm_id} AND checklist.opportunity_id = {opportunity_id}
            AND item.required AND item.status = 'pendente'
        ORDER BY checklist.id, item.position"
    )
    .select_as::<PendingItem>()
    .await
}

async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(IntakeChecklistTemplatePolicy::manage, firm_id).await?;
    let templates = query!(
        "SELECT id, name, practice_area, items FROM intake_checklist_templates
        WHERE firm_id = {firm_id} ORDER BY name, id"
    )
    .select_as::<Template>()
    .await?;
    Ok(inertia::render(
        "Erp/Crm/ChecklistTemplates",
        props! { firm => ctx.firm, templates => templates },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct TemplateInput {
    #[validate(required.message("Informe o nome do modelo."), max_length(80).message("Use até :max caracteres."))]
    name: String,
    practice_area: Option<String>,
    #[validate(min_items(1).message("Adicione pelo menos um item."), max_items(30).message("Adicione até :max itens."))]
    items: Vec<TemplateItemInput>,
}

#[laravel::input]
#[validate(authenticated)]
struct TemplateItemInput {
    #[validate(required.message("Informe o nome do item."), max_length(120).message("Use até :max caracteres."))]
    label: String,
    #[validate(one_of(["documento", "tarefa"]).message("Selecione um tipo de item válido."))]
    kind: String,
    required: bool,
}

impl TemplateInput {
    fn fields(&self) -> laravel::Result<(&str, Option<&str>, Value)> {
        let practice_area = self.practice_area.as_deref().filter(|area| !area.is_empty());
        if practice_area.is_some_and(|area| !PRACTICE_AREAS.contains(&area)) {
            return Err(field_error("practice_area", "Selecione uma área de atuação válida."));
        }
        let name = self.name.trim();
        if name.is_empty() {
            return Err(field_error("name", "Informe o nome do modelo."));
        }
        let items = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let label = item.label.trim();
                if label.is_empty() {
                    return Err(field_error(&format!("items.{index}.label"), "Informe o nome do item."));
                }
                Ok(json!({"label": label, "kind": item.kind, "required": item.required}))
            })
            .collect::<laravel::Result<Vec<_>>>()?;
        Ok((name, practice_area, Value::Array(items)))
    }
}

async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    user.authorize(IntakeChecklistTemplatePolicy::manage, firm_id).await?;
    let input: TemplateInput = request.validate().await?;
    let (name, practice_area, items) = input.fields()?;

    db::transaction(async |_| {
        let id = query!(
            "INSERT INTO intake_checklist_templates (firm_id, name, practice_area, items)
            VALUES ({firm_id}, {name}, {practice_area}, {items}) RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
        template_activity(firm_id, user.id, id, "intake_checklist_template.created").await
    })
    .await?;
    Ok(Redirect::to(TEMPLATES))
}

async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    find_template(firm_id, id).await?;
    user.authorize(IntakeChecklistTemplatePolicy::manage, firm_id).await?;
    let input: TemplateInput = request.validate().await?;
    let (name, practice_area, items) = input.fields()?;

    db::transaction(async |_| {
        query!(
            "UPDATE intake_checklist_templates SET name = {name}, practice_area = {practice_area}, items = {items}
            WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        template_activity(firm_id, user.id, id, "intake_checklist_template.updated").await
    })
    .await?;
    Ok(Redirect::to(TEMPLATES))
}

async fn find_template(firm_id: i64, id: i64) -> laravel::Result<IntakeChecklistTemplate> {
    IntakeChecklistTemplate::query()
        .filter(IntakeChecklistTemplate::firm_id.eq(firm_id) & IntakeChecklistTemplate::id.eq(id))
        .first_or_fail()
        .await
}

async fn template_activity(firm_id: i64, actor: i64, id: i64, action: &str) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        Some(actor),
        action,
        Some("IntakeChecklistTemplate"),
        Some(id),
        json!({}),
    )
    .await?;
    Ok(())
}

async fn apply(
    Authenticated(user): Authenticated<User>,
    Params((opportunity_id, template_id)): Params<(i64, i64)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let opportunity = find_opportunity(firm_id, opportunity_id).await?;
    let template = find_template(firm_id, template_id).await?;
    user.authorize(IntakeChecklistPolicy::manage, firm_id).await?;
    let contact_id = opportunity.contact_id;
    let member_id = ctx.membership.id;

    db::transaction(async |_| {
        let checklist_id = query!("INSERT INTO intake_checklists (firm_id, contact_id, opportunity_id, template_id, name)
            VALUES ({firm_id}, {contact_id}, {opportunity_id}, {template_id}, {template.name}) RETURNING id")
            .scalar::<i64>().await?.ok_or_else(|| laravel::abort(500))?;
        // The template row was read once, so its name and items always come from the same revision.
        query!("INSERT INTO intake_checklist_items (firm_id, checklist_id, position, label, required, kind, status_member_id)
            SELECT {firm_id}, {checklist_id}, position::int, item->>'label', (item->>'required')::boolean, item->>'kind', {member_id}
            FROM jsonb_array_elements({template.items}::jsonb) WITH ORDINALITY AS entry(item, position)")
            .insert().await?;
        record_activity(
            Some(firm_id), Some(user.id), "intake_checklist.applied", Some("IntakeChecklist"), Some(checklist_id),
            json!({"opportunity_id": opportunity_id, "template_id": template_id}),
        ).await
    }).await?;
    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}

#[laravel::input]
#[validate(authenticated)]
struct StatusInput {
    #[validate(one_of(["pendente", "recebido", "dispensado"]).message("Selecione um status válido."))]
    status: String,
    #[validate(max_length(160).message("Use até :max caracteres."))]
    waiver_reason: Option<String>,
}

#[derive(db::FromRow)]
struct ItemState {
    checklist_id: i64,
    contact_id: i64,
    status: String,
    waiver_reason: Option<String>,
}

/// Locks the checklist item and its checklist for the status change.
async fn load_item_for_update(firm_id: i64, id: i64) -> laravel::Result<ItemState> {
    query!(
        "SELECT item.checklist_id, checklist.contact_id, item.status, item.waiver_reason
        FROM intake_checklist_items AS item
        JOIN intake_checklists AS checklist ON checklist.firm_id = item.firm_id AND checklist.id = item.checklist_id
        WHERE item.firm_id = {firm_id} AND item.id = {id}
        FOR UPDATE OF item"
    )
    .select_one_as::<ItemState>()
    .await?
    .ok_or_else(|| laravel::abort(404))
}

/// A waiver needs a reason, and any other status must not carry one. Returns the trimmed reason, if any.
fn checked_waiver_reason(input: &StatusInput) -> laravel::Result<Option<&str>> {
    let reason = input
        .waiver_reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty());
    match (input.status.as_str(), reason) {
        ("dispensado", None) => Err(field_error("waiver_reason", "Informe um motivo para dispensar o item.")),
        ("pendente" | "recebido", Some(_)) => Err(field_error(
            "waiver_reason",
            "Informe um motivo apenas ao dispensar o item.",
        )),
        _ => Ok(reason),
    }
}

async fn update_item(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let member_id = ctx.membership.id;

    let contact_id = db::transaction(async |_| {
        let item = load_item_for_update(firm_id, id).await?;
        user.authorize(IntakeChecklistPolicy::manage, firm_id).await?;
        let input: StatusInput = request.validate().await?;
        let reason = checked_waiver_reason(&input)?;
        if item.status == input.status && item.waiver_reason.as_deref() == reason {
            return Ok(item.contact_id);
        }

        // TODO(#59): Attach Vault documents to the checklist item when storage is available.
        query!(
            "UPDATE intake_checklist_items SET status = {input.status}, waiver_reason = {reason},
            status_member_id = {member_id}, status_at = now()
            WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        record_activity(
            Some(firm_id),
            Some(user.id),
            "intake_checklist_item.status_changed",
            Some("IntakeChecklistItem"),
            Some(id),
            json!({"checklist_id": item.checklist_id, "from_status": item.status, "to_status": input.status}),
        )
        .await?;
        Ok(item.contact_id)
    })
    .await?;
    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}
