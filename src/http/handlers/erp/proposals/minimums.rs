//! The firm's seccional fee minimums that a proposal may cite.

use super::*;

pub(super) async fn minimums(firm_id: i64, area: &str) -> laravel::Result<Vec<SeccionalFeeMinimum>> {
    query!(
        "SELECT * FROM seccional_fee_minimums WHERE firm_id = {firm_id}
          AND (practice_area IS NULL OR practice_area = {area}) ORDER BY uf, service, id"
    )
    .select_as::<SeccionalFeeMinimum>()
    .await
}

pub(super) async fn verify_minimum(firm_id: i64, terms: &ProposalTerms) -> laravel::Result<()> {
    if let Some(id) = terms.minimum_id {
        proposals::find_minimum(firm_id, id).await?;
    }
    Ok(())
}
