use app::models::{ActivityLog, Firm, FirmUser, User};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;

const TEMPLATES: &str = "/erp/crm/checklist-templates";
const BOARD: &str = "/erp/crm/funil";

async fn seeded() -> laravel::Result<(Firm, User, User)> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    Ok((firm, admin, collaborator))
}

async fn opportunity(app: &Application, firm_id: i64, user: &User) -> laravel::Result<(i64, i64)> {
    app.post("/erp/crm/contacts")
        .acting_as(user)
        .form([("name", "Pessoa de teste"), ("email", "intake@example.test")])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    query!("SELECT contact_id, id FROM opportunities WHERE firm_id = {firm_id}")
        .select_one_as::<(i64, i64)>()
        .await
        .map(Option::unwrap)
}

fn template_input(first_label: &str) -> serde_json::Value {
    json!({"name": "Admissão", "practice_area": "civel", "items": [
        {"label": first_label, "kind": "documento", "required": true},
        {"label": "Confirmar cadastro", "kind": "tarefa", "required": false}
    ]})
}

async fn template(app: &Application, firm_id: i64, admin: &User) -> laravel::Result<i64> {
    app.post(TEMPLATES)
        .acting_as(admin)
        .json(template_input("Documento original"))
        .await
        .assert_redirect_to(TEMPLATES);
    query!("SELECT id FROM intake_checklist_templates WHERE firm_id = {firm_id} AND name = 'Admissão'")
        .scalar::<i64>()
        .await
        .map(Option::unwrap)
}

fn apply_path(opportunity_id: i64, template_id: i64) -> String {
    format!("/erp/crm/opportunities/{opportunity_id}/checklists/{template_id}")
}

fn item_path(id: i64) -> String {
    format!("/erp/crm/checklist-items/{id}")
}

async fn first_item(firm_id: i64, opportunity_id: i64) -> laravel::Result<i64> {
    query!(
        "SELECT item.id FROM intake_checklist_items AS item
        JOIN intake_checklists AS checklist ON checklist.firm_id = item.firm_id AND checklist.id = item.checklist_id
        WHERE item.firm_id = {firm_id} AND checklist.opportunity_id = {opportunity_id}
        ORDER BY item.id LIMIT 1"
    )
    .scalar::<i64>()
    .await
    .map(Option::unwrap)
}

#[laravel::test]
async fn intake_checklists_copy_templates_and_keep_previous_versions(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded().await?;
    let (contact, opportunity) = opportunity(&app, firm.id, &admin).await?;
    let template = template(&app, firm.id, &admin).await?;
    let mut invalid = template_input("Documento atualizado");
    invalid["items"][0]["kind"] = json!("assinatura");
    app.patch(format!("{TEMPLATES}/{template}"))
        .acting_as(&admin)
        .json(invalid)
        .await
        .assert_status(422)
        .assert_invalid_messages(&[("items.0.kind", "Selecione um tipo de item válido.")]);
    let detail = format!("/erp/crm/contacts/{contact}");
    let apply = apply_path(opportunity, template);
    app.post(&apply)
        .acting_as(&collaborator)
        .await
        .assert_redirect_to(&detail);
    app.patch(format!("{TEMPLATES}/{template}"))
        .acting_as(&admin)
        .json(template_input("Documento atualizado"))
        .await
        .assert_redirect_to(TEMPLATES);
    app.post(&apply).acting_as(&admin).await.assert_redirect_to(&detail);

    assert_both_versions_are_kept(&app, &collaborator, &detail).await;
    assert_template_logs(&app, firm.id, template).await;
    Ok(())
}

async fn assert_both_versions_are_kept(app: &Application, collaborator: &User, detail: &str) {
    app.get(detail)
        .acting_as(collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("checklists", 2)
        .equals("checklists.0.items.0.label", "Documento original")
        .equals("checklists.0.items.0.required", true)
        .equals("checklists.0.items.1.kind", "tarefa")
        .equals("checklists.1.items.0.label", "Documento atualizado");
}

async fn assert_template_logs(app: &Application, firm_id: i64, template: i64) {
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm_id, "action": "intake_checklist.applied"}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm_id, "action": "intake_checklist_template.updated", "subject_id": template}),
    )
    .await;
}

#[laravel::test]
async fn intake_checklist_status_and_rule_six_permissions(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded().await?;
    let (contact, opportunity) = opportunity(&app, firm.id, &admin).await?;
    let template = template(&app, firm.id, &admin).await?;
    let detail = format!("/erp/crm/contacts/{contact}");
    assert_collaborator_cannot_manage_templates(&app, &collaborator, template).await;
    app.post(apply_path(opportunity, template))
        .acting_as(&collaborator)
        .await
        .assert_redirect_to(&detail);

    let item = first_item(firm.id, opportunity).await?;
    let path = item_path(item);
    assert_invalid_status_changes_are_refused(&app, &collaborator, &path).await;
    let waiver_reason = "Item substituído";
    change_status_three_times(&app, &collaborator, (firm.id, item), &detail, waiver_reason).await?;
    assert_status_audit_omits_the_reason(firm.id, item, waiver_reason).await?;
    Ok(())
}

async fn assert_collaborator_cannot_manage_templates(app: &Application, collaborator: &User, template: i64) {
    app.get(TEMPLATES).acting_as(collaborator).await.assert_forbidden();
    app.post(TEMPLATES)
        .acting_as(collaborator)
        .json(template_input("Novo"))
        .await
        .assert_forbidden();
    app.patch(format!("{TEMPLATES}/{template}"))
        .acting_as(collaborator)
        .json(template_input("Edição"))
        .await
        .assert_forbidden();
}

async fn assert_invalid_status_changes_are_refused(app: &Application, collaborator: &User, path: &str) {
    for input in [
        json!({"status": "dispensado"}),
        json!({"status": "dispensado", "waiver_reason": "   "}),
        json!({"status": "dispensado", "waiver_reason": "a".repeat(161)}),
        json!({"status": "recebido", "waiver_reason": "Sem justificativa"}),
        json!({"status": "inventado"}),
    ] {
        app.patch(path)
            .acting_as(collaborator)
            .json(input)
            .await
            .assert_status(422);
    }
}

async fn change_status_three_times(
    app: &Application,
    collaborator: &User,
    (firm_id, item): (i64, i64),
    detail: &str,
    waiver_reason: &str,
) -> laravel::Result<()> {
    let path = item_path(item);
    for (status, reason) in [
        ("recebido", None),
        ("dispensado", Some(waiver_reason)),
        ("pendente", None),
    ] {
        app.patch(&path)
            .acting_as(collaborator)
            .json(json!({"status": status, "waiver_reason": reason}))
            .await
            .assert_redirect_to(detail);
        let member = FirmUser::active_in_firm(collaborator.id, firm_id).await?.unwrap();
        app.assert_database_has(
            "intake_checklist_items",
            json!({"firm_id": firm_id, "id": item, "status": status,
            "waiver_reason": reason, "status_member_id": member.id}),
        )
        .await;
    }
    Ok(())
}

async fn assert_status_audit_omits_the_reason(firm_id: i64, item: i64, waiver_reason: &str) -> laravel::Result<()> {
    let checklist_id =
        query!("SELECT checklist_id FROM intake_checklist_items WHERE firm_id = {firm_id} AND id = {item}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let activity = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(Some(firm_id))
                & ActivityLog::action.eq("intake_checklist_item.status_changed")
                & ActivityLog::subject_type.eq(Some("IntakeChecklistItem".to_string()))
                & ActivityLog::subject_id.eq(Some(item)),
        )
        .order_by(ActivityLog::id.asc())
        .get()
        .await?;
    assert_eq!(activity.len(), 3);
    let waiver = &activity[1];
    assert_eq!(
        waiver.metadata,
        json!({"checklist_id": checklist_id, "from_status": "recebido", "to_status": "dispensado"})
    );
    assert!(!serde_json::to_string(waiver)?.contains(waiver_reason));
    Ok(())
}

#[laravel::test]
async fn intake_checklists_scope_route_ids_before_validation(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded().await?;
    let (foreign_firm, foreign_admin) = foreign_firm_with_admin(&admin, firm.id).await?;
    let (_, local_opportunity) = opportunity(&app, firm.id, &admin).await?;
    let (foreign_contact, foreign_opportunity) = opportunity(&app, foreign_firm.id, &foreign_admin).await?;
    let local_template = template(&app, firm.id, &admin).await?;
    let foreign_template = template(&app, foreign_firm.id, &foreign_admin).await?;
    app.post(apply_path(foreign_opportunity, foreign_template))
        .acting_as(&foreign_admin)
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{foreign_contact}"));
    let foreign_item = first_item(foreign_firm.id, foreign_opportunity).await?;
    for (opportunity, template) in [
        (local_opportunity, foreign_template),
        (foreign_opportunity, local_template),
    ] {
        app.post(apply_path(opportunity, template))
            .acting_as(&collaborator)
            .await
            .assert_not_found();
    }
    app.patch(item_path(foreign_item))
        .acting_as(&collaborator)
        .json(json!({}))
        .await
        .assert_not_found();
    app.patch(format!("{TEMPLATES}/{foreign_template}"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_not_found();
    app.get(TEMPLATES)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("templates", 3)
        .missing("templates.0.firm_id");
    Ok(())
}

async fn foreign_firm_with_admin(admin: &User, firm_id: i64) -> laravel::Result<(Firm, User)> {
    let foreign_firm = create!(Firm::factory() {}).await?;
    let foreign_admin = create!(User::factory() {}).await?;
    let profile = FirmUser::active_in_firm(admin.id, firm_id).await?.unwrap().profile_id;
    create!(FirmUser {
        firm_id: foreign_firm.id,
        user_id: foreign_admin.id,
        profile_id: profile,
        active: true
    })
    .await?;
    Ok((foreign_firm, foreign_admin))
}

#[laravel::test]
async fn intake_checklist_warns_on_win_without_blocking_conversion(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
    let (contact_id, opportunity_id) = opportunity(&app, firm.id, &admin).await?;
    let template = template(&app, firm.id, &admin).await?;
    app.post(apply_path(opportunity_id, template))
        .acting_as(&admin)
        .await
        .assert_redirect();
    app.get(BOARD)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("opportunities.0.required_checklist_pending_count", 1);
    win_and_assert_pending_item_flash(&app, &admin, firm.id, opportunity_id).await?;
    app.assert_database_has(
        "opportunities",
        json!({"id": opportunity_id, "firm_id": firm.id, "status": "won"}),
    )
    .await;
    app.assert_database_has(
        "contacts",
        json!({"id": contact_id, "firm_id": firm.id, "contact_type": "client"}),
    )
    .await;
    Ok(())
}

async fn win_and_assert_pending_item_flash(
    app: &Application,
    admin: &User,
    firm_id: i64,
    opportunity_id: i64,
) -> laravel::Result<()> {
    let won = query!("SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND kind = 'won'")
        .scalar::<i64>()
        .await?
        .unwrap();
    let response = app
        .patch(format!("{BOARD}/oportunidades/{opportunity_id}/etapa"))
        .acting_as(admin)
        .form([("stage_id", won.to_string())])
        .follow_redirects()
        .await;
    response
        .assert_ok()
        .assert_inertia()
        .flash("intake_pending_items.0.label", "Documento original")
        .missing_flash("intake_pending_items.1");
    Ok(())
}
