//! A proposal whose terms no key opens (#519): the pages around it open, and the offer itself is refused in words.
use super::*;
use crate::common::encrypted::lose;

#[laravel::test]
async fn a_lost_proposal_is_refused_in_words_and_another_one_can_be_made(app: Application) -> laravel::Result<()> {
    let (_, admin, _, _, opportunity) = setup(&app).await?;
    let damaged = draft(&app, &admin, &opportunity).await?;
    lose("proposals", "terms", damaged.id).await?;

    let page = format!("{}/{}", base(opportunity.id), damaged.id);
    let answer = app
        .get(&page)
        .acting_as(&admin)
        .header("accept", "application/json")
        .await;
    answer.assert_status(422);
    assert!(answer.text().contains("Os termos guardados estão ilegíveis"));

    app.get(format!("/erp/crm/contacts/{}", opportunity.contact_id))
        .acting_as(&admin)
        .await
        .assert_ok();
    let healthy = draft(&app, &admin, &opportunity).await?;
    app.get(format!("{}/{}", base(opportunity.id), healthy.id))
        .acting_as(&admin)
        .await
        .assert_ok();
    Ok(())
}
