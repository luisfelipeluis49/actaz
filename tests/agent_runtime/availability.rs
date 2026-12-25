//! What the screens are told while the AI is off, and where their links lead (#519).

use super::seed::{BASE, panel};
use super::{app_with_gemini, enable_erp_ai, grant_agent_use, seeded_user, setup_firm_and_admin};
use crate::common::agents::app_with_ai_disabled;
use app::config::services::Gemini;
use app::services::agent_runtime::{ERP_AI_SETTINGS_PATH, ErpAiOff, erp_ai_off};
use laravel::testing::prelude::*;

#[laravel::test(app = app_with_gemini)]
async fn each_missing_part_has_its_own_reason_and_the_server_comes_first(app: Application) -> laravel::Result<()> {
    let _ = app;
    let config = laravel::config();
    let gemini = config.section::<Gemini>();
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    assert_eq!(erp_ai_off(gemini, Some(&firm)), Some(ErpAiOff::SwitchedOff));
    enable_erp_ai(&mut firm, &admin).await?;
    assert_eq!(erp_ai_off(gemini, Some(&firm)), None);

    let mut unpaid = gemini.clone();
    unpaid.paid_services = false;
    assert_eq!(erp_ai_off(&unpaid, Some(&firm)), Some(ErpAiOff::ServerTerms));
    unpaid.api_key = Some("  ".to_string());
    assert_eq!(erp_ai_off(&unpaid, None), Some(ErpAiOff::ServerKey));

    let identity = firm.public_site_identity.as_mut().expect("identity");
    identity.erp_ai_confirmed_on = None;
    assert_eq!(erp_ai_off(gemini, Some(&firm)), Some(ErpAiOff::NotAccepted));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn an_administrator_gets_a_link_that_is_a_page_they_can_open(app: Application) -> laravel::Result<()> {
    let (_, admin, _) = setup_firm_and_admin().await?;

    let off = panel(&app, &admin).await["ai_off"].clone();
    assert_eq!(off["reason"], "switched_off");
    assert_eq!(off["href"], ERP_AI_SETTINGS_PATH);
    let href = off["href"].as_str().expect("href");
    app.get(href).acting_as(&admin).await.assert_ok();

    let page = app.get(BASE).acting_as(&admin).await;
    assert_eq!(page.assert_inertia().page().props["ai_off"]["href"], href);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_person_who_cannot_change_the_setting_gets_no_link(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup_firm_and_admin().await?;
    let colleague = seeded_user("colaborador@gammarogoncalves.com.br").await?;
    grant_agent_use(firm.id, &colleague).await?;

    let off = panel(&app, &colleague).await["ai_off"].clone();
    assert_eq!(off["reason"], "switched_off");
    assert!(off["href"].is_null());
    let settings = app.get(ERP_AI_SETTINGS_PATH).acting_as(&colleague).await;
    settings.assert_forbidden();
    Ok(())
}

#[laravel::test(app = app_with_ai_disabled)]
async fn what_the_server_lacks_has_no_link_even_for_an_administrator(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;

    let off = panel(&app, &admin).await["ai_off"].clone();
    assert_eq!(off["reason"], "server_key");
    assert!(off["href"].is_null());

    let settings = app.get(ERP_AI_SETTINGS_PATH).acting_as(&admin).await;
    assert_eq!(settings.assert_inertia().page().props["ai_server_off"], "server_key");
    Ok(())
}
