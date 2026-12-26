//! One due date whose text no key opens (#519): the reminder still leaves, and so do the ones after it.

use super::{add, fixture, notifications, sweep_at};
use crate::common::encrypted::{PLACEHOLDER, lose, stored};
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_reminder_of_a_lost_title_still_leaves(_: Application) -> laravel::Result<()> {
    let fx = fixture().await?;
    let responsible = Some(fx.autonomo.id);
    let mut ids = Vec::new();
    for title in ["Procuração perdida", "Procuração legível"] {
        ids.push(add(fx.firm.id, &fx.admin, title, "2027-03-10", responsible, None).await?);
    }
    let kept = lose("document_obligations", "title_encrypted", ids[0]).await?;

    let report = sweep_at("2027-03-03").await?;

    assert_eq!(report.claimed, 2);
    let told = notifications(&fx.autonomo).await?;
    assert_eq!(told.len(), 2, "both are due");
    assert!(
        told.iter()
            .all(|(title, body)| !title.contains(PLACEHOLDER) && !body.contains(PLACEHOLDER))
    );
    let after = stored("document_obligations", "title_encrypted", ids[0]).await?;
    assert_eq!(after, Some(kept));
    Ok(())
}
