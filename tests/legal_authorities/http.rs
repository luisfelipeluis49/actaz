use app::models::LegalAuthority;
use app::services::legal_authorities::{FixtureAuthoritySource, sync_from_records, sync_from_source};
use laravel::testing::prelude::*;

use crate::common::agents::setup_firm_and_admin;
use crate::common::members::member_with_permissions;

use super::{sample_record, ts};

async fn seed_edited_sumula_479() -> laravel::Result<LegalAuthority> {
    sync_from_source(&FixtureAuthoritySource::curated())
        .await
        .expect("seed curated");
    let mut edited = sample_record(
        "STJ",
        "sumula",
        "Súmula 479",
        "Responsabilidade objetiva das instituições financeiras por fortuito interno e fraudes",
        "Texto atualizado para gerar histórico de revisão.",
        "https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=%27479%27.num.",
    );
    edited.retrieved_at = ts(1_766_275_200);
    let report = sync_from_records(&[edited]).await.expect("update authority");
    assert_eq!(report.text_updated, 1);

    LegalAuthority::query()
        .filter(LegalAuthority::identifier.eq("Súmula 479"))
        .first_or_fail()
        .await
}

#[laravel::test]
async fn authenticated_lawyer_can_browse_and_inspect_authorities_with_revisions(
    app: Application,
) -> laravel::Result<()> {
    let (_, admin, _) = setup_firm_and_admin().await?;
    let sumula = seed_edited_sumula_479().await?;

    let index_res = app
        .get("/erp/juridico/autoridades?q=479&court=STJ&kind=sumula")
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
        .acting_as(&admin)
        .await;
    index_res.assert_status(200);
    let index_page: serde_json::Value = serde_json::from_str(&index_res.text()).expect("inertia json");
    assert_eq!(index_page["component"], "Erp/Law/LegalAuthorities/Index");
    assert_eq!(index_page["props"]["total"], 1);
    assert_eq!(index_page["props"]["authorities"][0]["identifier"], "Súmula 479");

    let show_res = app
        .get(format!("/erp/juridico/autoridades/{}", sumula.id))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(&app).await)
        .acting_as(&admin)
        .await;
    show_res.assert_status(200);
    let show_page: serde_json::Value = serde_json::from_str(&show_res.text()).expect("inertia json");
    assert_eq!(show_page["component"], "Erp/Law/LegalAuthorities/Show");
    assert_eq!(show_page["props"]["authority"]["text_sha256"], sumula.text_sha256);
    assert_eq!(show_page["props"]["revisions"][0]["change_kind"], "text_changed");

    let missing_res = app.get("/erp/juridico/autoridades/99999999").acting_as(&admin).await;
    missing_res.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn unauthenticated_requests_to_authorities_redirect_to_login(app: Application) -> laravel::Result<()> {
    let index_res = app.get("/erp/juridico/autoridades").await;
    index_res.assert_status(302);

    let show_res = app.get("/erp/juridico/autoridades/1").await;
    show_res.assert_status(302);
    Ok(())
}

#[laravel::test]
async fn member_without_law_cases_view_gets_403_on_authorities(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup_firm_and_admin().await?;
    let sumula = seed_edited_sumula_479().await?;
    let outsider = member_with_permissions(&firm, &["agenda.view"]).await?;

    let index_res = app.get("/erp/juridico/autoridades").acting_as(&outsider).await;
    index_res.assert_status(403);

    let show_res = app
        .get(format!("/erp/juridico/autoridades/{}", sumula.id))
        .acting_as(&outsider)
        .await;
    show_res.assert_status(403);
    Ok(())
}
