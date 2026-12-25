use app::support::practice_areas::PRACTICE_AREAS;

use super::*;

// --- Dismissal ----------------------------------------------------------------------------------------------------

#[laravel::test]
async fn the_responsible_lawyer_dismisses_with_a_reason_and_snooze(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    app.travel_to(
        "2026-06-30T18:00:00Z"
            .parse::<laravel::time::Timestamp>()
            .expect("timestamp"),
    );

    assert_dismissal_validation(&app, &fx).await;

    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.lawyer)
        .form([("reason", "  Aguardando sentença  "), ("dismissed_until", "2026-08-01")])
        .await
        .assert_redirect();

    let alert = StagnationAlert::find_or_fail(fx.alert_mine.id).await?;
    assert_eq!(alert.status, "dismissed");
    assert_eq!(alert.dismissed_by_id, Some(fx.lawyer.id));
    assert_eq!(alert.dismissed_reason.as_deref(), Some("Aguardando sentença"));
    assert_eq!(alert.dismissed_until, Some(civil::date(2026, 8, 1)));
    assert!(alert.dismissed_at.is_some());
    assert_dismissal_logged(&fx, &alert).await?;

    // A second dismissal is a validation error, not a 500.
    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.lawyer)
        .form([("reason", "De novo")])
        .await
        .assert_invalid_messages(&[("reason", "Este alerta já foi descartado ou resolvido.")]);
    Ok(())
}

/// A missing reason and a return date that is not after today are rejected.
async fn assert_dismissal_validation(app: &Application, fx: &Fixture) {
    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.lawyer)
        .form([("reason", ""), ("dismissed_until", "")])
        .await
        .assert_invalid_messages(&[("reason", "Informe o motivo do descarte.")]);
    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.lawyer)
        .form([("reason", "Aguardando sentença"), ("dismissed_until", "2026-06-30")])
        .await
        .assert_invalid_messages(&[("dismissed_until", "A data de retorno deve ser posterior a hoje.")]);
}

/// The dismissal is logged against the alert and its case, without the free-text reason.
async fn assert_dismissal_logged(fx: &Fixture, alert: &StagnationAlert) -> laravel::Result<()> {
    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("stagnation_alert.dismissed") & ActivityLog::subject_id.eq(alert.id))
        .first()
        .await?
        .expect("dismissal logged");
    assert_eq!(log.user_id, Some(fx.lawyer.id));
    assert_eq!(log.metadata["legal_case_id"], fx.case_mine.id);
    assert!(
        !log.metadata.to_string().contains("Aguardando"),
        "the reason stays out of the log"
    );
    Ok(())
}

#[laravel::test]
async fn dismissing_needs_manage_or_being_responsible(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;

    // The viewer neither manages cases nor is responsible for the case.
    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.viewer)
        .form([("reason", "Sem motivo")])
        .await
        .assert_forbidden();
    // The lawyer is not responsible for the admin's case and cannot manage cases.
    app.post(dismiss_path(&fx.alert_other))
        .acting_as(&fx.lawyer)
        .form([("reason", "Sem motivo")])
        .await
        .assert_forbidden();
    // `law.cases.manage` may dismiss any alert it can see.
    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.admin_a)
        .form([("reason", "Revisado pelo sócio")])
        .await
        .assert_redirect();

    assert_eq!(StagnationAlert::find_or_fail(fx.alert_other.id).await?.status, "open");
    assert_eq!(
        StagnationAlert::find_or_fail(fx.alert_mine.id).await?.status,
        "dismissed"
    );
    Ok(())
}

#[laravel::test]
async fn other_firms_and_sealed_alerts_return_404(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let manager = member_with_permissions(&fx.firm_a, &["law.cases.view", "law.cases.manage"]).await?;

    app.post(dismiss_path(&fx.alert_b))
        .acting_as(&fx.admin_a)
        .form([("reason", "Tentativa")])
        .await
        .assert_not_found();
    app.post(dismiss_path(&fx.alert_sealed))
        .acting_as(&manager)
        .form([("reason", "Tentativa")])
        .await
        .assert_not_found();

    assert_eq!(StagnationAlert::find_or_fail(fx.alert_b.id).await?.status, "open");
    assert_eq!(StagnationAlert::find_or_fail(fx.alert_sealed.id).await?.status, "open");
    assert_eq!(fx.sealed.firm_id, fx.firm_a.id);
    assert_eq!(fx.case_other.firm_id, fx.firm_a.id);
    Ok(())
}

// --- Rules --------------------------------------------------------------------------------------------------------

const RULES: &str = "/erp/juridico/processos-parados/regras";

#[laravel::test]
async fn rules_need_law_stagnation_manage(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let manager = member_with_permissions(&fx.firm_a, &["law.cases.view", "law.cases.manage"]).await?;

    app.get(RULES).acting_as(&manager).await.assert_forbidden();
    app.post(RULES)
        .acting_as(&manager)
        .form([("practice_area", "direito-do-trabalho"), ("days", "30")])
        .await
        .assert_forbidden();

    app.get(RULES)
        .acting_as(&fx.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Stagnation/Rules")
        .satisfies("rules", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["practice_area"].is_null() && rows[0]["days"] == 60
        });
    Ok(())
}

#[laravel::test]
async fn admins_add_update_and_delete_area_overrides(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    assert_override_validation(&app, &fx).await;
    let rule = add_update_and_delete_override(&app, &fx).await?;
    assert_override_actions(&rule).await?;
    Ok(())
}

/// Days outside 7..=730, an unknown area and a duplicate area are all rejected.
async fn assert_override_validation(app: &Application, fx: &Fixture) {
    for (days, message) in [
        ("6", "Informe no mínimo 7 dias."),
        ("731", "Informe no máximo 730 dias."),
    ] {
        app.post(RULES)
            .acting_as(&fx.admin_a)
            .form([("practice_area", "direito-do-trabalho"), ("days", days)])
            .await
            .assert_invalid_messages(&[("days", message)]);
    }
    app.post(RULES)
        .acting_as(&fx.admin_a)
        .form([("practice_area", "direito-espacial"), ("days", "30")])
        .await
        .assert_invalid_messages(&[("practice_area", "Selecione uma área válida.")]);
    app.post(RULES)
        .acting_as(&fx.admin_a)
        .form([("practice_area", ""), ("days", "30")])
        .await
        .assert_invalid_messages(&[(
            "practice_area",
            "Já existe uma regra para esta área. Altere a regra existente.",
        )]);
}

/// Creates a 7-day override for labour law, changes it to 730 days, then deletes it. Returns the deleted rule.
async fn add_update_and_delete_override(app: &Application, fx: &Fixture) -> laravel::Result<StagnationRule> {
    app.post(RULES)
        .acting_as(&fx.admin_a)
        .form([("practice_area", "direito-do-trabalho"), ("days", "7")])
        .await
        .assert_redirect();
    let rule = StagnationRule::query()
        .filter(StagnationRule::firm_id.eq(fx.firm_a.id) & StagnationRule::practice_area.eq("direito-do-trabalho"))
        .first()
        .await?
        .expect("override created");
    assert_eq!(rule.days, 7);

    app.put(format!("{RULES}/{}", rule.id))
        .acting_as(&fx.admin_a)
        .form([("days", "730")])
        .await
        .assert_redirect();
    assert_eq!(StagnationRule::find_or_fail(rule.id).await?.days, 730);

    app.delete(format!("{RULES}/{}", rule.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_redirect();
    assert!(StagnationRule::find(rule.id).await?.is_none());
    Ok(rule)
}

/// The rule's activity log records its create, update and delete, in that order.
async fn assert_override_actions(rule: &StagnationRule) -> laravel::Result<()> {
    let actions: Vec<String> = ActivityLog::query()
        .filter(ActivityLog::subject_type.eq("StagnationRule") & ActivityLog::subject_id.eq(rule.id))
        .order_by(ActivityLog::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|log| log.action)
        .collect();
    assert_eq!(
        actions,
        [
            "stagnation_rule.created",
            "stagnation_rule.updated",
            "stagnation_rule.deleted"
        ]
    );
    Ok(())
}

/// The page offers every area and lists the rules in the order of the titles, after the firm default.
#[laravel::test]
async fn every_practice_area_can_have_a_rule(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    for (slug, _) in PRACTICE_AREAS.iter().rev() {
        app.post(RULES)
            .acting_as(&fx.admin_a)
            .form([("practice_area", *slug), ("days", "45")])
            .await
            .assert_redirect();
    }
    let of = |rows: &[Value], key: &str| -> Vec<Option<String>> {
        rows.iter().map(|row| row[key].as_str().map(str::to_owned)).collect()
    };
    let slugs: Vec<_> = PRACTICE_AREAS
        .iter()
        .map(|(slug, _)| Some((*slug).to_owned()))
        .collect();
    let page = app.get(RULES).acting_as(&fx.admin_a).await;
    page.assert_ok()
        .assert_inertia()
        .satisfies("practice_areas", |options: Vec<Value>| of(&options, "value") == slugs)
        .satisfies("rules", |rows: Vec<Value>| {
            rows[0]["practice_area"].is_null() && of(&rows[1..], "practice_area") == slugs
        });
    Ok(())
}

#[laravel::test]
async fn another_firms_rules_return_404(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let foreign = create!(StagnationRule {
        firm_id: fx.firm_b.id,
        practice_area: None::<String>,
        days: 90,
    })
    .await?;

    app.put(format!("{RULES}/{}", foreign.id))
        .acting_as(&fx.admin_a)
        .form([("days", "30")])
        .await
        .assert_not_found();
    app.delete(format!("{RULES}/{}", foreign.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();
    app.get(RULES)
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .satisfies("rules", |rows: Vec<Value>| {
            rows.iter().all(|row| row["id"] != foreign.id)
        });

    assert_eq!(StagnationRule::find_or_fail(foreign.id).await?.days, 90);
    Ok(())
}
