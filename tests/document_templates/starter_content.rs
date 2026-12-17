use super::fixture;
use app::services::document_templates::starter;
use laravel::db;
use laravel::testing::prelude::*;

#[laravel::test]
async fn starter_content_loads_once_and_is_marked(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let first = Box::pin(starter::load(f.firm.id, f.admin.id)).await?;
    assert_eq!(first.clauses_created, 5);
    assert_eq!(first.templates_created, 2);
    let second = Box::pin(starter::load(f.firm.id, f.admin.id)).await?;
    assert_eq!(
        second,
        starter::StarterReport::default(),
        "loading again changes nothing"
    );

    let firm_id = f.firm.id;
    let unmarked = db::query!(
        "SELECT count(*) FROM document_template_versions v
         JOIN document_templates t ON t.id = v.template_id
         WHERE t.firm_id = {firm_id} AND t.name LIKE 'Modelo inicial: %'
           AND (v.change_note IS NULL OR v.change_note <> 'modelo inicial: revisar antes do uso')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(unmarked, 0, "every starter version carries the review note");
    Ok(())
}
