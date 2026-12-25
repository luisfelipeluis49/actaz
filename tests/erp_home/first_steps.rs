use super::*;
use app::models::Contact;
use laravel::db;

const HIDE: &str = "/erp/primeiros-passos/ocultar";

/// The steps as `key:done`, or nothing when the page has no list.
async fn steps(app: &Application, user: &User) -> Vec<String> {
    let listed = prop(app, user, "first_steps").await;
    let listed = listed.as_array().cloned().unwrap_or_default();
    listed
        .iter()
        .map(|step| format!("{}:{}", step["key"].as_str().expect("a key"), step["done"]))
        .collect()
}

#[laravel::test]
async fn a_new_firm_is_told_where_to_begin_until_it_hides_the_list(app: Application) -> laravel::Result<()> {
    let (firm, admin) = other_office().await?;

    assert_eq!(
        steps(&app, &admin).await,
        [
            "team:false",
            "oab:false",
            "client:false",
            "case:false",
            "rates:false",
            "two_factor:false"
        ]
    );
    create!(Contact::factory() {
        firm_id: firm.id,
    })
    .await?;
    case(&firm, "Primeiro processo", None).await?;
    assert_eq!(steps(&app, &admin).await[2..4], ["client:true", "case:true"]);

    app.post(HIDE).acting_as(&admin).await.assert_redirect_to("/erp");
    assert!(steps(&app, &admin).await.is_empty());
    Ok(())
}

#[laravel::test]
async fn a_case_that_the_person_may_not_see_does_not_tick_the_step(app: Application) -> laravel::Result<()> {
    let (firm, admin) = other_office().await?;
    let lawyer = User::factory().create().await?;
    add_member(&firm, &lawyer, seeded_profile("AutonomousLawyer").await?.id).await?;
    sealed_case(&firm, &lawyer, "Segredo de justiça", None).await?;
    // Administrators see every case through this permission; without it, only an allow-list shows a sealed one.
    db::query!(
        "DELETE FROM profile_permission
         WHERE permission_id IN (SELECT id FROM permissions WHERE key = 'law.cases.all.view')"
    )
    .delete()
    .await?;

    assert_eq!(steps(&app, &admin).await[3], "case:false");
    Ok(())
}

#[laravel::test]
async fn only_an_administrator_sees_the_first_steps(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;

    assert!(steps(&app, &office.lawyer).await.is_empty());
    assert!(!steps(&app, &office.admin).await.is_empty());
    Ok(())
}
