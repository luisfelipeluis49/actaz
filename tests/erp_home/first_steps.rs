use super::*;
use app::models::Contact;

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
async fn only_an_administrator_sees_the_first_steps(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;

    assert!(steps(&app, &office.lawyer).await.is_empty());
    assert!(!steps(&app, &office.admin).await.is_empty());
    Ok(())
}
