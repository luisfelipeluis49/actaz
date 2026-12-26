//! One monitor whose number no key opens (#519): the daily check goes on to the other cases and says what is wrong.

use super::*;
use crate::common::encrypted::{PLACEHOLDER, lose};
use app::services::process_monitoring::REASON_UNREADABLE_CNJ;

const PAGE: &str = "/erp/juridico/monitoramento";

#[laravel::test]
async fn the_sweep_passes_a_lost_number_and_switching_on_again_repairs_it(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let lost_case = case(&w, OTHER_CASE_NUMBER, &w.lawyer).await?;
    let healthy_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let lost_id = process_monitoring::enable(w.firm.id, w.admin.id, &lost_case, "fake").await?;
    let healthy_id = process_monitoring::enable(w.firm.id, w.admin.id, &healthy_case, "fake").await?;
    lose("process_monitors", "cnj_number_encrypted", lost_id).await?;
    let fake = FakeProcessDataSource::new();
    fake.add(CNJ_DIGITS, movement("m-1", 1_790_000_000, "Despacho"));
    fake.add(OTHER_DIGITS, movement("o-1", 1_790_000_000, "Outro despacho"));
    let (limiter, _) = limiter();

    let report = Box::pin(process_monitoring::sweep(fake.as_ref(), &limiter)).await?;

    assert_eq!((report.checked, report.failed, report.new_movements), (2, 1, 1));
    assert_eq!(movement_count(healthy_id, "lida").await?, 1);
    let reason = db::query!("SELECT last_error FROM process_monitors WHERE id = {lost_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    assert_eq!(reason.as_deref(), Some(REASON_UNREADABLE_CNJ));
    let page = app.get(PAGE).acting_as(&w.admin).await;
    page.assert_ok();
    assert!(page.text().contains("número CNJ guardado está ilegível"));

    let (_, revision) = monitor_of(lost_case.id).await?;
    process_monitoring::deactivate(w.firm.id, w.admin.id, lost_id, revision).await?;
    process_monitoring::enable(w.firm.id, w.admin.id, &lost_case, "fake").await?;
    make_due(lost_id).await?;
    let report = Box::pin(process_monitoring::sweep(fake.as_ref(), &limiter)).await?;
    assert_eq!((report.failed, report.new_movements), (0, 1));
    Ok(())
}

#[laravel::test]
async fn a_lost_movement_stays_in_the_list_of_the_case(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let id = process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.add(CNJ_DIGITS, movement("m-1", 1_790_000_000, "Despacho perdido"));
    fake.add(CNJ_DIGITS, movement("m-2", 1_790_100_000, "Despacho legível"));
    let (limiter, _) = limiter();
    Box::pin(process_monitoring::sweep(fake.as_ref(), &limiter)).await?;
    let damaged = db::query!("SELECT id FROM process_movements WHERE monitor_id = {id} AND source_movement_id = 'm-1'")
        .scalar::<i64>()
        .await?
        .expect("movement");
    lose("process_movements", "description_encrypted", damaged).await?;

    let page = app
        .get(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&w.admin)
        .await;
    page.assert_ok();
    let text = page.text();
    assert!(text.contains(PLACEHOLDER) && text.contains("Despacho legível"));
    Ok(())
}
