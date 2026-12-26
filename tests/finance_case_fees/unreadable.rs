//! One agreement or fee event whose reference no key opens (#519): the page of the case still lists all of them.

use super::*;
use crate::common::encrypted::{assert_opens, lose};

#[laravel::test]
async fn the_fees_of_the_case_open_with_a_lost_reference(app: Application) -> laravel::Result<()> {
    let (firm, admin, legal_case, client_id, _) = setup().await?;
    let member_id = member(firm.id, admin.id).await?;
    let agreement = |reference: &'static str, adds: Option<bool>| case_fees::NewAgreement {
        contract_reference: Some(reference),
        previous_fee: case_fees::PreviousFee { adds, replaced: &[] },
        ..agreements::contract_v1_input(legal_case.id, client_id, member_id, admin.id)
    };
    case_fees::create_agreement(firm.id, agreement("Contrato legível", None)).await?;
    let damaged = case_fees::create_agreement(firm.id, agreement("Contrato perdido", Some(false))).await?;
    lose("case_fee_agreements", "contract_reference_encrypted", damaged).await?;
    lose("case_fee_agreements", "retention_clause_encrypted", damaged).await?;

    let page = format!("/erp/juridico/cases/{}/honorarios", legal_case.id);
    assert_opens(&app, &admin, &page, "Contrato legível").await;
    Ok(())
}
