use app::models::{Contact, Firm, FirmUser, User};
use laravel::testing::prelude::*;
use laravel::{db, model::create};

use super::{BOARD, intake, seeded, stage};

#[laravel::test]
async fn intake_distributes_by_area_and_open_load(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
    let firm_id = firm.id;
    enable_distribution_for_everyone(firm_id).await?;
    let (first, second) = eligible_members(firm_id).await?;
    // Both workloads are zero. A NULL timestamp must beat a lower ID.
    db::query!("UPDATE firm_user SET last_assigned_at = now() WHERE firm_id = {firm_id} AND id = {first}")
        .update()
        .await?;
    let last_opportunity = assert_round_robin(&app, firm_id, &admin, first, second).await?;
    let lost = stage(firm_id, "Perdido").await?;
    lose_opportunity(&app, &admin, last_opportunity, lost).await;

    let lost_exact = assert_exact_area_beats_open_load(&app, firm_id, &admin, second).await?;
    // Restore the second member's open workload before checking the first member's score.
    lose_opportunity(&app, &admin, lost_exact, lost).await;
    backdate_assignment(firm_id, second).await?;
    let (_, opportunity) = intake(&app, firm_id, &admin, "Carga sem encerrados").await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": opportunity, "responsible_member_id": first}),
    )
    .await;
    assert_auto_assignment_is_logged(&app, firm_id, opportunity, first).await;
    app.post("/erp/crm/contacts")
        .acting_as(&admin)
        .json(json!({"name": "Lead inválido", "practice_area": "invalid"}))
        .await
        .assert_status(422);
    Ok(())
}

async fn enable_distribution_for_everyone(firm_id: i64) -> laravel::Result<()> {
    db::query!("UPDATE firms SET crm_auto_distribution_enabled = TRUE WHERE id = {firm_id}")
        .update()
        .await?;
    db::query!(
        "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
        SELECT firm_id, id, 'outro' FROM firm_user WHERE firm_id = {firm_id}"
    )
    .statement()
    .await?;
    Ok(())
}

async fn eligible_members(firm_id: i64) -> laravel::Result<(i64, i64)> {
    #[derive(db::FromRow)]
    struct MemberId {
        id: i64,
    }
    let eligible = db::query!(
        "SELECT member.id FROM firm_user member
        JOIN profiles ON profiles.id = member.profile_id
        WHERE member.firm_id = {firm_id} AND profiles.name IN ('Administrator', 'AutonomousLawyer')
        ORDER BY member.id"
    )
    .select_as::<MemberId>()
    .await?;
    let [first, second] = eligible.as_slice() else {
        panic!("expected two eligible members");
    };
    Ok((first.id, second.id))
}

async fn backdate_assignment(firm_id: i64, member_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE firm_user SET last_assigned_at = now() - interval '1 day'
        WHERE firm_id = {firm_id} AND id = {member_id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn assert_round_robin(
    app: &Application,
    firm_id: i64,
    admin: &User,
    first: i64,
    second: i64,
) -> laravel::Result<i64> {
    let mut last_opportunity = 0;
    for (index, expected) in [second, first, second, first].into_iter().enumerate() {
        if index == 2 {
            // Both have one open opportunity. An older timestamp must beat a lower ID.
            backdate_assignment(firm_id, second).await?;
        }
        let (_, opportunity) = intake(app, firm_id, admin, &format!("Lead {index}")).await?;
        last_opportunity = opportunity;
        app.assert_database_has(
            "opportunities",
            json!({
                "firm_id": firm_id, "id": opportunity, "responsible_member_id": expected
            }),
        )
        .await;
        assert_eq!(
            db::query!(
                "SELECT count(*) FROM follow_ups WHERE firm_id = {firm_id}
            AND opportunity_id = {opportunity} AND responsible_member_id = {expected}"
            )
            .scalar::<i64>()
            .await?,
            Some(3)
        );
    }
    Ok(last_opportunity)
}

async fn lose_opportunity(app: &Application, admin: &User, opportunity: i64, lost_stage: i64) {
    app.patch(format!("{BOARD}/oportunidades/{opportunity}/etapa"))
        .acting_as(admin)
        .json(json!({"stage_id": lost_stage, "loss_reason": "preco"}))
        .await
        .assert_redirect_to(BOARD);
}

/// The exact match has two open leads, while the outro-only member has one. Returns the new opportunity.
async fn assert_exact_area_beats_open_load(
    app: &Application,
    firm_id: i64,
    admin: &User,
    second: i64,
) -> laravel::Result<i64> {
    db::query!(
        "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
         VALUES ({firm_id}, {second}, 'civel')"
    )
    .statement()
    .await?;
    let name = "Área exata com maior carga";
    app.post("/erp/crm/contacts")
        .acting_as(admin)
        .json(json!({"name": name, "practice_area": "civel"}))
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
        .first_or_fail()
        .await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "contact_id": contact.id, "responsible_member_id": second}),
    )
    .await;
    Ok(
        db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact.id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn assert_auto_assignment_is_logged(app: &Application, firm_id: i64, opportunity: i64, first: i64) {
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm_id, "subject_id": opportunity, "action": "opportunity.auto_assigned",
            "metadata": {"firm_user_id": first, "opportunity_id": opportunity, "candidate_count": 2, "score": 1}}),
    )
    .await;
}

#[laravel::test]
async fn distribution_settings_and_candidate_pool_are_firm_scoped(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded().await?;
    let firm_id = firm.id;
    let administrator = FirmUser::active_in_firm(admin.id, firm_id).await?.unwrap();
    let (other, foreign) = foreign_member(administrator.profile_id).await?;
    assert_foreign_member_and_collaborator_are_refused(&app, &admin, &collaborator, foreign.id).await;

    let admin_member_id = administrator.id;
    let areas_path = format!("/adm/users/{admin_member_id}/practice-areas");
    assert_practice_area_updates(&app, &admin, &areas_path, firm_id, admin_member_id).await?;
    let (_, off) = intake(&app, firm_id, &admin, "Desativado").await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": off, "responsible_member_id": null}),
    )
    .await;

    app.patch("/adm/lead-distribution")
        .acting_as(&admin)
        .json(json!({"enabled": true}))
        .await
        .assert_redirect_to("/adm/users");
    seed_candidate_pool(firm_id, other.id, foreign.id).await?;
    for (name, area) in [("Área específica", "civel"), ("Fallback", "criminal")] {
        assert_auto_assigned_to_the_only_candidate(&app, &admin, firm_id, admin_member_id, (name, area)).await?;
    }
    assert_no_responsible_without_practice_areas(&app, &admin, &areas_path, firm_id).await?;
    Ok(())
}

async fn foreign_member(profile_id: i64) -> laravel::Result<(Firm, FirmUser)> {
    let other = create!(Firm::factory() {}).await?;
    let other_user = create!(User::factory() {}).await?;
    let foreign = create!(FirmUser {
        firm_id: other.id,
        user_id: other_user.id,
        profile_id,
        active: true
    })
    .await?;
    Ok((other, foreign))
}

async fn assert_foreign_member_and_collaborator_are_refused(
    app: &Application,
    admin: &User,
    collaborator: &User,
    foreign_id: i64,
) {
    app.patch(format!("/adm/users/{foreign_id}/practice-areas"))
        .acting_as(admin)
        .json(json!({"practice_areas": false}))
        .await
        .assert_not_found();
    app.patch("/adm/lead-distribution")
        .acting_as(collaborator)
        .json(json!({"enabled": true}))
        .await
        .assert_forbidden();
}

async fn assert_practice_area_updates(
    app: &Application,
    admin: &User,
    areas_path: &str,
    firm_id: i64,
    admin_member_id: i64,
) -> laravel::Result<()> {
    app.patch(areas_path)
        .acting_as(admin)
        .json(json!({"practice_areas": ["outro"]}))
        .await
        .assert_redirect_to("/adm/users");
    app.patch(areas_path)
        .acting_as(admin)
        .json(json!({"practice_areas": ["civel", "invalid"]}))
        .await
        .assert_status(422);
    assert_eq!(
        db::query!(
            "SELECT string_agg(practice_area, ',' ORDER BY practice_area) FROM firm_user_practice_areas
            WHERE firm_id = {firm_id} AND firm_user_id = {admin_member_id}"
        )
        .scalar::<String>()
        .await?,
        Some("outro".to_owned())
    );
    Ok(())
}

/// Gives every firm member and the foreign member the civel area, then leaves only the administrator active.
async fn seed_candidate_pool(firm_id: i64, other_id: i64, foreign_id: i64) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
        SELECT firm_id, id, 'civel' FROM firm_user WHERE firm_id = {firm_id} OR id = {foreign_id}
        AND firm_id = {other_id}"
    )
    .statement()
    .await?;
    db::query!(
        "UPDATE firm_user AS member SET active = false FROM profiles AS profile
        WHERE member.firm_id = {firm_id} AND member.profile_id = profile.id AND profile.name = 'AutonomousLawyer'"
    )
    .update()
    .await?;
    Ok(())
}

async fn assert_auto_assigned_to_the_only_candidate(
    app: &Application,
    admin: &User,
    firm_id: i64,
    admin_member_id: i64,
    (name, area): (&str, &str),
) -> laravel::Result<()> {
    app.post("/erp/crm/contacts")
        .acting_as(admin)
        .json(json!({"name": name, "practice_area": area}))
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
        .first_or_fail()
        .await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "contact_id": contact.id,
        "practice_area": area, "responsible_member_id": admin_member_id}),
    )
    .await;
    let opportunity_id =
        db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact.id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_single_candidate_log(app, firm_id, opportunity_id, admin_member_id, area).await?;
    Ok(())
}

async fn assert_single_candidate_log(
    app: &Application,
    firm_id: i64,
    opportunity_id: i64,
    admin_member_id: i64,
    area: &str,
) -> laravel::Result<()> {
    app.assert_database_has(
        "activity_log",
        json!({
            "action": "opportunity.auto_assigned", "firm_id": firm_id, "subject_id": opportunity_id,
            "metadata": {"firm_user_id": admin_member_id, "opportunity_id": opportunity_id, "candidate_count": 1,
                "score": i64::from(area == "criminal")}
        }),
    )
    .await;
    assert_eq!(
        db::query!(
            "SELECT jsonb_exists(metadata::jsonb, 'practice_area') FROM activity_log
            WHERE firm_id = {firm_id} AND subject_id = {opportunity_id} AND action = 'opportunity.auto_assigned'"
        )
        .scalar::<bool>()
        .await?,
        Some(false)
    );
    Ok(())
}

async fn assert_no_responsible_without_practice_areas(
    app: &Application,
    admin: &User,
    areas_path: &str,
    firm_id: i64,
) -> laravel::Result<()> {
    app.patch(areas_path)
        .acting_as(admin)
        .json(json!({"practice_areas": []}))
        .await
        .assert_redirect_to("/adm/users");
    app.post("/erp/crm/contacts")
        .acting_as(admin)
        .json(json!({"name": "Sem responsável", "practice_area": "civel"}))
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq("Sem responsável"))
        .first_or_fail()
        .await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "contact_id": contact.id,
        "practice_area": "civel", "responsible_member_id": null}),
    )
    .await;
    Ok(())
}
