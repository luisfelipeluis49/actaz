use app::models::{Contact, Firm, User};
use laravel::testing::prelude::*;
use laravel::{db, model::create};

use super::{BOARD, grant_funnel_manage, intake, seeded, stage};

#[laravel::test]
async fn funnel_public_intake_opens_a_generic_card_in_the_first_open_stage(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = seeded().await?;
    submit_public_forms(&app).await;

    let novo = stage(firm.id, "Novo").await?;
    for email in ["marina@example.com", "paulo@example.com"] {
        let contact = Contact::query()
            .filter(Contact::firm_id.eq(firm.id) & Contact::email.eq(email))
            .first_or_fail()
            .await?;
        let contact_id = contact.id;
        let rows = db::query!(
            "SELECT title FROM opportunities
                WHERE firm_id = {firm.id} AND contact_id = {contact_id} AND stage_id = {novo} AND status = 'open'"
        )
        .scalar::<String>()
        .await?;
        assert_eq!(rows.as_deref(), Some("Atendimento inicial"));
    }
    Ok(())
}

/// LGPD art. 6º III: the card title never repeats the requester's subject or description.
async fn submit_public_forms(app: &Application) {
    app.post("/chatbot/leads")
        .from("/")
        .form([
            ("name", "Marina Alves"),
            ("email", "marina@example.com"),
            ("subject", "Assunto sigiloso"),
            ("description", "Detalhes da triagem."),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Paulo"),
            ("last_name", "Lima"),
            ("email", "paulo@example.com"),
            ("phone", "11999990000"),
            ("message", "Mensagem do formulário."),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
}

#[laravel::test]
async fn funnel_rejects_foreign_contacts_and_stage_changes_before_validation(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded().await?;
    let foreign_firm = create!(Firm::factory() {}).await?;
    let foreign_contact = create!(Contact::factory() { firm_id: foreign_firm.id }).await?;
    let foreign_stage = stage(foreign_firm.id, "Triagem").await?;
    assert_foreign_records_are_not_found(&app, &admin, foreign_contact.id, foreign_firm.id, foreign_stage).await;

    let (contact, _) = intake(&app, firm.id, &admin, "Nova matéria").await?;
    app.post(format!("/erp/crm/contacts/{contact}/opportunities"))
        .acting_as(&admin)
        .form([("title", "Revisão contratual"), ("practice_area", "empresarial")])
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{contact}"));
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm.id, "contact_id": contact, "title": "Revisão contratual",
        "practice_area": "empresarial", "status": "open"}),
    )
    .await;
    assert_contact_page_opportunities(&app, &admin, &collaborator, contact).await;
    Ok(())
}

/// AGENTS.md §5.1: another firm's records answer 404 even when the payload is invalid.
async fn assert_foreign_records_are_not_found(
    app: &Application,
    admin: &User,
    foreign_contact_id: i64,
    foreign_firm_id: i64,
    foreign_stage: i64,
) {
    app.post(format!("/erp/crm/contacts/{foreign_contact_id}/opportunities"))
        .acting_as(admin)
        .json(json!({}))
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/etapas/{foreign_stage}/posicao"))
        .acting_as(admin)
        .json(json!({"direction": "sideways"}))
        .await
        .assert_not_found();
    app.delete(format!("{BOARD}/etapas/{foreign_stage}"))
        .acting_as(admin)
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/etapas/{foreign_stage}"))
        .acting_as(admin)
        .json(json!({}))
        .await
        .assert_not_found();
    app.assert_database_has(
        "funnel_stages",
        json!({"firm_id": foreign_firm_id, "id": foreign_stage, "name": "Triagem"}),
    )
    .await;
}

async fn assert_contact_page_opportunities(app: &Application, admin: &User, collaborator: &User, contact: i64) {
    app.get(format!("/erp/crm/contacts/{contact}"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("opportunities", 2)
        .equals("opportunities.0.title", "Revisão contratual")
        .equals("can_edit_opportunities", true);
    app.get(format!("/erp/crm/contacts/{contact}"))
        .acting_as(collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("opportunities", 2)
        .equals("can_edit_opportunities", false)
        .has_count("opportunity_members", 0);
}

#[laravel::test]
async fn funnel_lets_collaborators_move_only_administrative_stages(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded().await?;
    let (_, opportunity) = intake(&app, firm.id, &admin, "Agendamento").await?;
    let path = format!("{BOARD}/oportunidades/{opportunity}/etapa");
    let triagem = stage(firm.id, "Triagem").await?;
    let lost = stage(firm.id, "Perdido").await?;

    // Viewing the board needs crm.contacts.view; moving needs crm.funnel.manage.
    app.get(BOARD)
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_move", false)
        .equals("can_manage_stages", false);
    app.patch(&path)
        .acting_as(&collaborator)
        .form([("stage_id", triagem.to_string())])
        .await
        .assert_forbidden();

    grant_funnel_manage(&collaborator, firm.id).await?;
    // EOAB art. 1º II: scheduling and triage logistics stay open to non-lawyers.
    app.patch(&path)
        .acting_as(&collaborator)
        .form([("stage_id", triagem.to_string())])
        .await
        .assert_redirect_to(BOARD);
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm.id, "id": opportunity, "stage_id": triagem}),
    )
    .await;

    assert_loss_reason_only_on_the_lost_stage(&app, &admin, &path, (firm.id, opportunity), (triagem, lost)).await?;
    Ok(())
}

/// A loss reason belongs only to a move into the lost stage.
async fn assert_loss_reason_only_on_the_lost_stage(
    app: &Application,
    admin: &User,
    path: &str,
    (firm_id, opportunity): (i64, i64),
    (triagem, lost): (i64, i64),
) -> laravel::Result<()> {
    let novo = stage(firm_id, "Novo").await?;
    app.patch(path)
        .acting_as(admin)
        .json(json!({"stage_id": novo, "loss_reason": "preco"}))
        .await
        .assert_status(422);
    app.patch(path)
        .acting_as(admin)
        .json(json!({"stage_id": lost, "loss_reason": "Cliente difícil"}))
        .await
        .assert_status(422);
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": opportunity, "stage_id": triagem, "loss_reason": null}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn funnel_seeds_default_stages_for_new_firms(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let firm_id = firm.id;
    let names = db::query!(
        "SELECT string_agg(name || ':' || kind, ',' ORDER BY kind <> 'open', kind = 'lost', position)
            FROM funnel_stages WHERE firm_id = {firm_id}"
    )
    .scalar::<String>()
    .await?;
    assert_eq!(
        names.as_deref(),
        Some("Novo:open,Triagem:open,Reunião:open,Proposta enviada:open,Ganho:won,Perdido:lost")
    );
    // A second won stage violates the one-terminal-per-kind invariant.
    let duplicate = db::query!(
        "INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES ({firm_id}, 'Outro ganho', 9, 'won')"
    )
    .statement()
    .await;
    assert!(duplicate.is_err());
    Ok(())
}

#[laravel::test]
async fn funnel_rejects_blank_stage_names_and_titles(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Espaços").await?;
    let novo = stage(firm.id, "Novo").await?;
    app.post(format!("{BOARD}/etapas"))
        .acting_as(&admin)
        .json(json!({"name": "   "}))
        .await
        .assert_status(422);
    app.patch(format!("{BOARD}/etapas/{novo}"))
        .acting_as(&admin)
        .json(json!({"name": "   "}))
        .await
        .assert_status(422);
    app.post(format!("/erp/crm/contacts/{contact}/opportunities"))
        .acting_as(&admin)
        .json(json!({"title": "   ", "practice_area": "civel"}))
        .await
        .assert_status(422);
    app.patch(format!("{BOARD}/oportunidades/{opportunity}"))
        .acting_as(&admin)
        .json(json!({"title": "   ", "practice_area": "civel"}))
        .await
        .assert_status(422);
    Ok(())
}
