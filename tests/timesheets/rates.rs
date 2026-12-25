//! Hourly rates are typed in reais and stored in cents (#485).

use super::*;

const WRONG: &str = "Escreva um valor em reais, como 1.500,00.";

async fn stored_rate(membership_id: i64) -> laravel::Result<Option<i64>> {
    Ok(
        query!("SELECT default_hourly_rate_cents FROM firm_user WHERE id = {membership_id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
    )
}

#[laravel::test]
async fn a_member_rate_is_typed_in_reais(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    let membership_id = member(f.firm.id, f.collaborator.id).await?;
    let band = band_id(f.firm.id, "associado_pleno").await?;
    let save = |rate: &str| {
        app.post("/erp/horas/tarifas/membros")
            .acting_as(&f.admin)
            .json(json!({"membership_id": membership_id, "rate_band_id": band, "hourly_rate_brl": rate}))
    };
    for (typed, cents) in [
        ("500,00", Some(50_000)),
        ("1.500,00", Some(150_000)),
        ("80", Some(8_000)),
        ("", None),
    ] {
        save(typed).await.assert_redirect();
        assert_eq!(stored_rate(membership_id).await?, cents, "{typed}");
    }
    save("350,00").await.assert_redirect();
    for typed in ["500.00", "1.50", "-1,00", "1.5000,00", "10,999", "abc"] {
        save(typed).await.assert_invalid_messages(&[("hourly_rate_brl", WRONG)]);
    }
    save("10.000.000.000,01")
        .await
        .assert_invalid_messages(&[("hourly_rate_brl", "O valor é alto demais para uma hora.")]);
    assert_eq!(stored_rate(membership_id).await?, Some(35_000));
    Ok(())
}

#[laravel::test]
async fn the_rates_of_a_case_are_typed_in_reais(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    let (pleno, junior) = (
        band_id(f.firm.id, "associado_pleno").await?,
        band_id(f.firm.id, "associado_junior").await?,
    );
    let path = format!("/erp/horas/processos/{}/configuracao", f.legal_case.id);
    let save = |mode: &str, single: &str, rate: &str| {
        let overrides = json!({pleno.to_string(): rate, junior.to_string(): ""});
        app.post(&path)
            .acting_as(&f.admin)
            .json(json!({"billing_mode": mode, "blended_rate_brl": single, "overrides_brl": overrides}))
    };
    save("blended", "1.500,00", "500,00").await.assert_redirect();
    let page = app.get(&path).acting_as(&f.admin).await.assert_ok().assert_inertia();
    assert_eq!(page.prop("config.blended_rate_cents").unwrap(), "150000");
    let rates = json!([{"rate_band_id": pleno, "rate_cents": "50000"}]);
    assert_eq!(page.prop("overrides").unwrap(), &rates);

    let refused = [
        ("blended", "500.00", WRONG),
        ("blended", "", "Informe a tarifa única."),
        ("por_hora", "1.50", WRONG),
    ];
    for (mode, single, message) in refused {
        save(mode, single, "500,00")
            .await
            .assert_invalid_messages(&[("blended_rate_brl", message)]);
    }
    save("por_hora", "", "500.00")
        .await
        .assert_invalid_messages(&[(&format!("overrides_brl.{pleno}"), WRONG)]);
    let page = app.get(&path).acting_as(&f.admin).await.assert_ok().assert_inertia();
    assert_eq!(
        page.prop("overrides").unwrap(),
        &rates,
        "a refused save changes nothing"
    );
    Ok(())
}

/// A page opened before the rates were typed in reais sends them in cents, under the old names (#485).
#[laravel::test]
async fn an_old_page_never_erases_a_stored_rate(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    let membership_id = member(f.firm.id, f.collaborator.id).await?;
    let band = band_id(f.firm.id, "associado_pleno").await?;
    let case_path = format!("/erp/horas/processos/{}/configuracao", f.legal_case.id);
    let post = |path: &str, body: Value| app.post(path).acting_as(&f.admin).json(body);
    let members = "/erp/horas/tarifas/membros";
    post(
        members,
        json!({"membership_id": membership_id, "rate_band_id": band, "hourly_rate_brl": "350,00"}),
    )
    .await
    .assert_redirect();
    let config = json!({"billing_mode": "blended", "blended_rate_brl": "1.500,00", "overrides_brl": {band.to_string(): "500,00"}});
    post(&case_path, config).await.assert_redirect();

    for cents in ["45000", ""] {
        let old = json!({"membership_id": membership_id, "rate_band_id": band, "hourly_rate_cents": cents});
        post(members, old).await.assert_invalid(&["hourly_rate_cents"]);
        let old =
            json!({"billing_mode": "por_hora", "blended_rate_cents": cents, "overrides": {band.to_string(): cents}});
        assert_eq!(post(&case_path, old).await.status(), 422);
    }
    let old = json!({"billing_mode": "por_hora", "overrides": {band.to_string(): "45000"}});
    post(&case_path, old).await.assert_invalid(&["overrides"]);

    assert_eq!(stored_rate(membership_id).await?, Some(35_000));
    let page = app
        .get(&case_path)
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(page.prop("config.billing_mode").unwrap(), "blended");
    assert_eq!(page.prop("config.blended_rate_cents").unwrap(), "150000");
    let rates = json!([{"rate_band_id": band, "rate_cents": "50000"}]);
    assert_eq!(page.prop("overrides").unwrap(), &rates);
    Ok(())
}
