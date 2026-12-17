use super::*;

// --- Page ---------------------------------------------------------------------------------------------------------

#[laravel::test]
async fn the_page_needs_login_and_law_cases_view(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let outsider = member_with_permissions(&fx.firm_a, &["agenda.view"]).await?;

    app.get("/erp/juridico/processos-parados").await.assert_redirect();
    app.get("/erp/juridico/processos-parados")
        .acting_as(&outsider)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn mine_lists_the_users_alerts_and_all_lists_every_visible_one(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;

    app.get("/erp/juridico/processos-parados")
        .acting_as(&fx.lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Stagnation/Index")
        .equals("filters.scope", "mine")
        .equals("can_manage_rules", false)
        .satisfies("alerts.data", |rows: Vec<Value>| {
            // The sealed case's responsible lawyer was put on its allow-list when it was sealed.
            ids(&rows) == vec![fx.alert_sealed.id, fx.alert_mine.id]
                && rows[0]["case_title"] == "Divórcio litigioso sigiloso"
                && rows[1]["can_dismiss"] == true
        });

    app.get("/erp/juridico/processos-parados?scope=all")
        .acting_as(&fx.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_manage_rules", true)
        .satisfies("alerts.data", |rows: Vec<Value>| {
            ids(&rows) == vec![fx.alert_other.id, fx.alert_sealed.id, fx.alert_mine.id]
                && rows.iter().all(|row| row["can_dismiss"] == true)
        });

    app.get("/erp/juridico/processos-parados?scope=all&practice_area=direito-tributario")
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .satisfies("alerts.data", |rows: Vec<Value>| ids(&rows) == vec![fx.alert_other.id]);
    Ok(())
}

#[laravel::test]
async fn sealed_cases_and_other_firms_alerts_are_never_listed(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;

    app.get("/erp/juridico/processos-parados?scope=all")
        .acting_as(&fx.viewer)
        .await
        .assert_inertia()
        .satisfies("alerts.data", |rows: Vec<Value>| {
            let shown = ids(&rows);
            shown == vec![fx.alert_other.id, fx.alert_mine.id]
                && rows.iter().all(|row| row["can_dismiss"] == false)
                && !serde_json::to_string(&rows).unwrap_or_default().contains("Divórcio")
        });

    app.get("/erp/juridico/processos-parados?scope=all")
        .acting_as(&fx.admin_b)
        .await
        .assert_inertia()
        .satisfies("alerts.data", |rows: Vec<Value>| ids(&rows) == vec![fx.alert_b.id]);
    Ok(())
}

#[laravel::test]
async fn the_dashboard_shows_the_users_open_alerts(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let no_cases = member_with_permissions(&fx.firm_a, &["agenda.view"]).await?;

    app.get("/erp")
        .acting_as(&fx.lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Dashboard")
        .equals("stagnation_alerts.open_count", 2)
        .satisfies("stagnation_alerts.top", |rows: Vec<Value>| {
            ids(&rows) == vec![fx.alert_sealed.id, fx.alert_mine.id]
        });

    app.get("/erp")
        .acting_as(&fx.viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("stagnation_alerts.open_count", 0);

    app.get("/erp")
        .acting_as(&no_cases)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("stagnation_alerts", Value::Null);
    Ok(())
}
