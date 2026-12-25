//! "Configurações fiscais" (#519): one page for every tax setting, where each part is only for who may change it.

use super::access::grant;
use super::fixture;
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const PAGE: &str = "/erp/adm/impostos/config";

#[laravel::test]
async fn each_part_is_there_only_for_who_may_change_it(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let parts = async |user| {
        let page = app.get(PAGE).acting_as(user).await.assert_ok().assert_inertia();
        ["profile", "iss", "nfse"].map(|part| page.prop(part).is_some_and(|value| !value.is_null()))
    };
    assert_eq!(parts(&f.admin).await, [true, true, true]);

    app.get(PAGE).acting_as(&f.colaborador).await.assert_status(403);
    grant(&f.colaborador, f.firm.id, "finance.manage").await?;
    assert_eq!(parts(&f.colaborador).await, [false, true, false]);
    grant(&f.colaborador, f.firm.id, "impostos.gerir").await?;
    assert_eq!(parts(&f.colaborador).await, [true, true, false]);
    Ok(())
}

/// The profile of the estimate does not exist for an autônomo, who still has a regime, an ISS rate and notes.
#[laravel::test]
async fn an_autonomo_reaches_the_regime_the_iss_and_the_notes(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let id = f.firm.id;
    query!(
        "UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={id}"
    )
    .update()
    .await?;
    let page = app.get(PAGE).acting_as(&f.admin).await.assert_ok().assert_inertia();
    assert_eq!(page.prop("fiscal.legal_form"), Some(&json!("autonomo_pf")));
    assert_eq!(page.prop("profile"), Some(&Value::Null));
    assert_eq!(page.prop("iss.settings.iss_rate_bps"), Some(&json!(500)));
    assert!(page.prop("nfse.settings").is_some());
    Ok(())
}

/// The forms that moved here come back here.
#[laravel::test]
async fn the_regime_and_the_iss_are_saved_and_come_back_to_the_page(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let regime = json!({
        "legal_form": "sociedade", "tax_regime": "lucro_presumido", "revenue_recognition": "competencia"
    });
    let iss = json!({ "iss_rate_percent": "2.00", "iss_withheld": false, "iss_fixo": false });
    for (path, body) in [
        ("/erp/financeiro/configuracoes", regime),
        ("/erp/financeiro/faturamento/configuracoes", iss),
    ] {
        let saved = app.patch(path).acting_as(&f.admin).json(body).await;
        saved.assert_redirect_to(PAGE);
    }
    let stored = query!("SELECT tax_regime, revenue_recognition, iss_rate_bps FROM firms WHERE id = {f.firm.id}")
        .select_one_as::<(String, String, Option<i32>)>()
        .await?;
    assert_eq!(
        stored,
        Some(("lucro_presumido".into(), "competencia".into(), Some(200)))
    );
    Ok(())
}
