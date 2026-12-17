use app::models::{Contact, Firm, FirmUser, User};
use laravel::testing::prelude::*;
use laravel::{db, model::create};

use super::{BOARD, intake, seeded, stage};

#[laravel::test]
async fn intake_distributes_by_area_and_open_load(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
    let firm_id = firm.id;
    db::query!("UPDATE firms SET crm_auto_distribution_enabled = TRUE WHERE id = {firm_id}")
        .update()
        .await?;
    db::query!(
        "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
        SELECT firm_id, id, 'outro' FROM firm_user WHERE firm_id = {firm_id}"
    )
    .statement()
    .await?;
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
    // Both workloads are zero. A NULL timestamp must beat a lower ID.
    db::query!("UPDATE firm_user SET last_assigned_at = now() WHERE firm_id = {firm_id} AND id = {first.id}")
        .update()
        .await?;
    let mut last_opportunity = 0;
    for (index, expected) in [second.id, first.id, second.id, first.id].into_iter().enumerate() {
        if index == 2 {
            // Both have one open opportunity. An older timestamp must beat a lower ID.
            db::query!(
                "UPDATE firm_user SET last_assigned_at = now() - interval '1 day'
                WHERE firm_id = {firm_id} AND id = {second.id}"
            )
            .update()
            .await?;
        }
        let (_, opportunity) = intake(&app, firm_id, &admin, &format!("Lead {index}")).await?;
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
    let lost = stage(firm_id, "Perdido").await?;
    app.patch(format!("{BOARD}/oportunidades/{last_opportunity}/etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": lost, "loss_reason": "preco"}))
        .await
        .assert_redirect_to(BOARD);

    // The exact match has two open leads, while the outro-only member has one.
    db::query!(
        "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
         VALUES ({firm_id}, {second.id}, 'civel')"
    )
    .statement()
    .await?;
    let name = "Área exata com maior carga";
    app.post("/erp/crm/contacts")
        .acting_as(&admin)
        .json(json!({"name": name, "practice_area": "civel"}))
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
        .first_or_fail()
        .await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "contact_id": contact.id, "responsible_member_id": second.id}),
    )
    .await;

    // Restore the second member's open workload before checking the first member's score.
    let lost_exact = db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.patch(format!("{BOARD}/oportunidades/{lost_exact}/etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": lost, "loss_reason": "preco"}))
        .await
        .assert_redirect_to(BOARD);
    db::query!(
        "UPDATE firm_user SET last_assigned_at = now() - interval '1 day'
        WHERE firm_id = {firm_id} AND id = {second.id}"
    )
    .update()
    .await?;
    let (_, opportunity) = intake(&app, firm_id, &admin, "Carga sem encerrados").await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": opportunity, "responsible_member_id": first.id}),
    )
    .await;

    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm_id, "subject_id": opportunity, "action": "opportunity.auto_assigned",
            "metadata": {"firm_user_id": first.id, "opportunity_id": opportunity, "candidate_count": 2, "score": 1}}),
    )
    .await;
    app.post("/erp/crm/contacts")
        .acting_as(&admin)
        .json(json!({"name": "Lead inválido", "practice_area": "invalid"}))
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn distribution_settings_and_candidate_pool_are_firm_scoped(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded().await?;
    let firm_id = firm.id;
    let administrator = FirmUser::active_in_firm(admin.id, firm_id).await?.unwrap();
    let other = create!(Firm::factory() {}).await?;
    let other_user = create!(User::factory() {}).await?;
    let foreign = create!(FirmUser {
        firm_id: other.id,
        user_id: other_user.id,
        profile_id: administrator.profile_id,
        active: true
    })
    .await?;
    let foreign_path = format!("/adm/users/{}/practice-areas", foreign.id);
    app.patch(&foreign_path)
        .acting_as(&admin)
        .json(json!({"practice_areas": false}))
        .await
        .assert_not_found();
    app.patch("/adm/lead-distribution")
        .acting_as(&collaborator)
        .json(json!({"enabled": true}))
        .await
        .assert_forbidden();

    let admin_member_id = administrator.id;
    let areas_path = format!("/adm/users/{admin_member_id}/practice-areas");
    app.patch(&areas_path)
        .acting_as(&admin)
        .json(json!({"practice_areas": ["outro"]}))
        .await
        .assert_redirect_to("/adm/users");
    app.patch(&areas_path)
        .acting_as(&admin)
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
    db::query!(
        "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
        SELECT firm_id, id, 'civel' FROM firm_user WHERE firm_id = {firm_id} OR id = {foreign.id}
        AND firm_id = {other.id}"
    )
    .statement()
    .await?;
    db::query!(
        "UPDATE firm_user AS member SET active = false FROM profiles AS profile
        WHERE member.firm_id = {firm_id} AND member.profile_id = profile.id AND profile.name = 'AutonomousLawyer'"
    )
    .update()
    .await?;

    for (name, area, expected) in [
        ("Área específica", "civel", Some(admin_member_id)),
        ("Fallback", "criminal", Some(admin_member_id)),
    ] {
        app.post("/erp/crm/contacts")
            .acting_as(&admin)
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
            "practice_area": area, "responsible_member_id": expected}),
        )
        .await;
        let opportunity_id =
            db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact.id}")
                .scalar::<i64>()
                .await?
                .unwrap();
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
    }

    app.patch(&areas_path)
        .acting_as(&admin)
        .json(json!({"practice_areas": []}))
        .await
        .assert_redirect_to("/adm/users");
    app.post("/erp/crm/contacts")
        .acting_as(&admin)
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
