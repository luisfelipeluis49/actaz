//! A won opportunity becomes a case (#498): the form suggests its client and the matching practice area.

use app::models::{Firm, FirmUser, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::board::move_to_stage;
use super::{BOARD, intake, seeded, stage};
use crate::common::members::member_with_permissions;

async fn form(app: &Application, user: &User, opportunity: i64) -> TestResponse {
    app.get(format!("/erp/juridico/processos/novo?oportunidade={opportunity}"))
        .acting_as(user)
        .await
}

async fn set_area(opportunity: i64, area: &str) -> laravel::Result<()> {
    db::query!("UPDATE opportunities SET practice_area = {area} WHERE id = {opportunity}")
        .update()
        .await?;
    Ok(())
}

#[laravel::test]
async fn a_won_opportunity_suggests_the_matching_area(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Pessoa de teste").await?;
    set_area(opportunity, "familia").await?;
    form(&app, &admin, opportunity)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("suggestion", json!(null));

    let won = stage(firm.id, "Ganho").await?;
    move_to_stage(&app, &admin, &format!("{BOARD}/oportunidades/{opportunity}/etapa"), won).await;
    for (area, suggested) in [
        ("civel", json!("direito-civil")),
        ("trabalhista", json!("direito-do-trabalho")),
        ("previdenciario", json!("direito-previdenciario")),
        ("criminal", json!("direito-penal")),
        ("familia", json!("direito-de-familia-e-sucessoes")),
        ("tributario", json!("direito-tributario")),
        ("empresarial", json!("direito-empresarial")),
        ("consumidor", json!("direito-do-consumidor")),
        ("outro", json!(null)),
    ] {
        set_area(opportunity, area).await?;
        form(&app, &admin, opportunity)
            .await
            .assert_ok()
            .assert_inertia()
            .component("Erp/Law/Cases/Form")
            .equals("legal_case", json!(null))
            .equals(
                "suggestion",
                json!({ "contact_id": contact, "practice_area": suggested }),
            );
    }
    app.assert_database_count("legal_cases", 0).await;
    Ok(())
}

#[laravel::test]
async fn the_opportunity_of_another_firm_does_not_exist(app: Application) -> laravel::Result<()> {
    let (_, admin, _) = seeded().await?;
    let other = create!(Firm::factory() {}).await?;
    let other_admin = create!(User::factory() {}).await?;
    let own = FirmUser::query()
        .filter(FirmUser::user_id.eq(admin.id))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: other.id,
        user_id: other_admin.id,
        profile_id: own.profile_id,
        active: true
    })
    .await?;
    let (_, foreign) = intake(&app, other.id, &other_admin, "Outro escritório").await?;
    form(&app, &admin, foreign).await.assert_not_found();
    form(&app, &other_admin, foreign).await.assert_ok();
    Ok(())
}

/// Who may register cases but not see contacts learns nothing about an opportunity. The entry on the contact page is for
/// who may do both.
#[laravel::test]
async fn the_suggestion_needs_both_permissions(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Pessoa de teste").await?;
    let registrar = member_with_permissions(&firm, &["law.cases.view", "law.cases.manage"]).await?;
    form(&app, &registrar, opportunity).await.assert_forbidden();
    app.get("/erp/juridico/processos/novo")
        .acting_as(&registrar)
        .await
        .assert_ok();

    let receptionist = member_with_permissions(&firm, &["crm.contacts.view"]).await?;
    form(&app, &receptionist, opportunity).await.assert_forbidden();
    for (user, can_create) in [(&admin, true), (&receptionist, false)] {
        app.get(format!("/erp/crm/contacts/{contact}"))
            .acting_as(user)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("can_create_cases", can_create);
    }
    Ok(())
}
