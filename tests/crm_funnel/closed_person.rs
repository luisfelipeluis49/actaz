//! Won and lost opportunities keep the person they had when the membership ends; open ones do not (#519).

use app::models::{Contact, FirmUser, Profile, User};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::{db, model::create};

use super::{BOARD, seeded, stage};
use crate::common::crm::user;

struct Scene {
    firm_id: i64,
    admin: User,
    lawyer: FirmUser,
}

impl Scene {
    async fn new() -> laravel::Result<Self> {
        let (firm, admin, _) = seeded().await?;
        let lawyer = FirmUser::active_in_firm(user("autonomo").await?.id, firm.id)
            .await?
            .unwrap();
        Ok(Self {
            firm_id: firm.id,
            admin,
            lawyer,
        })
    }

    /// An opportunity of the lawyer in the first stage of this kind (`open`, `won` or `lost`).
    async fn opportunity(&self, kind: &str) -> laravel::Result<(i64, i64)> {
        let contact = create!(Contact::factory() { firm_id: self.firm_id }).await?;
        let id = db::query!(
            "INSERT INTO opportunities (firm_id, contact_id, title, stage_id, practice_area, status, responsible_member_id,
                                        won_at, lost_at, loss_reason)
             SELECT {self.firm_id}, {contact.id}, 'Atendimento', id, 'civel', kind, {self.lawyer.id},
                    CASE WHEN kind = 'won' THEN now() END, CASE WHEN kind = 'lost' THEN now() END,
                    CASE WHEN kind = 'lost' THEN 'outro' END
             FROM funnel_stages WHERE firm_id = {self.firm_id} AND kind = {kind} ORDER BY position LIMIT 1
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .unwrap();
        Ok((contact.id, id))
    }

    async fn person_of(&self, id: i64) -> laravel::Result<Option<i64>> {
        Ok(
            db::query!("SELECT responsible_member_id FROM opportunities WHERE firm_id = {self.firm_id} AND id = {id}")
                .scalar::<Option<i64>>()
                .await?
                .flatten(),
        )
    }

    async fn deactivate_lawyer(&self) -> laravel::Result<()> {
        db::query!("UPDATE firm_user SET active = false WHERE firm_id = {self.firm_id} AND id = {self.lawyer.id}")
            .update()
            .await?;
        Ok(())
    }

    async fn reopen(&self, app: &Application, id: i64) -> laravel::Result<()> {
        let stage_id = stage(self.firm_id, "Novo").await?;
        app.patch(format!("{BOARD}/oportunidades/{id}/etapa"))
            .acting_as(&self.admin)
            .json(json!({ "stage_id": stage_id }))
            .await
            .assert_redirect_to(BOARD);
        Ok(())
    }

    async fn edit(&self, app: &Application, id: i64, person: i64) -> TestResponse {
        app.patch(format!("{BOARD}/oportunidades/{id}"))
            .acting_as(&self.admin)
            .json(json!({ "title": "Título novo", "practice_area": "civel", "responsible_member_id": person }))
            .await
    }
}

#[laravel::test]
async fn only_open_opportunities_lose_a_person_who_leaves(_app: Application) -> laravel::Result<()> {
    let scene = Scene::new().await?;
    let (_, open) = scene.opportunity("open").await?;
    let (_, won) = scene.opportunity("won").await?;
    let (_, lost) = scene.opportunity("lost").await?;
    scene.deactivate_lawyer().await?;
    assert_eq!(scene.person_of(open).await?, None);
    assert_eq!(scene.person_of(won).await?, Some(scene.lawyer.id));
    assert_eq!(scene.person_of(lost).await?, Some(scene.lawyer.id));
    Ok(())
}

#[laravel::test]
async fn a_change_of_profile_leaves_closed_opportunities_alone_too(_app: Application) -> laravel::Result<()> {
    let scene = Scene::new().await?;
    let (_, open) = scene.opportunity("open").await?;
    let (_, won) = scene.opportunity("won").await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("Collaborator"))
        .first_or_fail()
        .await?;
    db::query!(
        "UPDATE firm_user SET profile_id = {profile.id} WHERE firm_id = {scene.firm_id} AND id = {scene.lawyer.id}"
    )
    .update()
    .await?;
    assert_eq!(scene.person_of(open).await?, None);
    assert_eq!(scene.person_of(won).await?, Some(scene.lawyer.id));
    Ok(())
}

#[laravel::test]
async fn a_reopened_opportunity_comes_back_without_a_person_who_left(app: Application) -> laravel::Result<()> {
    let scene = Scene::new().await?;
    let (_, with_person) = scene.opportunity("won").await?;
    scene.reopen(&app, with_person).await?;
    assert_eq!(scene.person_of(with_person).await?, Some(scene.lawyer.id));

    let (_, won) = scene.opportunity("won").await?;
    scene.deactivate_lawyer().await?;
    scene.reopen(&app, won).await?;
    assert_eq!(scene.person_of(won).await?, None);
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": scene.firm_id, "action": "opportunity.reassigned", "subject_id": won,
            "metadata": {"from_responsible_member_id": scene.lawyer.id, "to_responsible_member_id": null}}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn an_edit_may_keep_the_former_person_of_a_closed_opportunity_only(app: Application) -> laravel::Result<()> {
    let scene = Scene::new().await?;
    let (contact, won) = scene.opportunity("won").await?;
    let (_, open) = scene.opportunity("open").await?;
    scene.deactivate_lawyer().await?;

    scene
        .edit(&app, won, scene.lawyer.id)
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{contact}"));
    assert_eq!(scene.person_of(won).await?, Some(scene.lawyer.id));
    scene.edit(&app, open, scene.lawyer.id).await.assert_status(422);

    let admin = FirmUser::active_in_firm(scene.admin.id, scene.firm_id).await?.unwrap();
    scene.edit(&app, won, admin.id).await.assert_redirect();
    scene.edit(&app, won, scene.lawyer.id).await.assert_status(422);
    assert_eq!(scene.person_of(won).await?, Some(admin.id));
    Ok(())
}

#[laravel::test]
async fn the_pages_show_a_removed_person_in_words(app: Application) -> laravel::Result<()> {
    let scene = Scene::new().await?;
    let (contact, won) = scene.opportunity("won").await?;
    app::services::member_removal::remove(scene.admin.id, &scene.lawyer, &Default::default()).await?;
    assert_eq!(scene.person_of(won).await?, Some(scene.lawyer.id));

    let board = app.get(BOARD).acting_as(&scene.admin).await.assert_inertia();
    let contact_page = app
        .get(format!("/erp/crm/contacts/{contact}"))
        .acting_as(&scene.admin)
        .await
        .assert_inertia();
    for cards in [board.prop("opportunities"), contact_page.prop("opportunities")] {
        let cards = cards.and_then(|cards| cards.as_array()).expect("opportunities");
        let card = cards
            .iter()
            .find(|card| card["id"] == json!(won))
            .expect("the won card");
        let name = card["responsible_name"].as_str().unwrap_or_default();
        assert!(name.starts_with("Usuário removido ("), "{name}");
    }
    Ok(())
}
