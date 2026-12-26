//! `get_case_financial_summary` says which of the agreed fees count today: several can, and not always the newest (#519).

use super::{Desk, WEDNESDAY, case_and_client, setup_firm_and_admin};
use crate::common::parse::instant;
use app::models::{FirmUser, User};
use app::services::case_fees::{self, NewAgreement, PreviousFee};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// Each agreement: its kind, its first day, and whether it goes on top of the fees before it.
const AGREED: [(&str, &str, Option<bool>); 4] = [
    ("contratual_mensal", "2028-01-01", None),
    ("contratual_mensal", "2029-01-01", Some(false)),
    ("exito", "2029-02-01", None),
    ("contratual_fixo", "2029-06-01", Some(true)),
];

async fn agree(firm_id: i64, admin: &User, case_id: i64) -> laravel::Result<()> {
    let member = FirmUser::active_in_firm(admin.id, firm_id).await?.expect("member");
    for (fee_kind, effective_on, adds) in AGREED {
        let success = fee_kind == "exito";
        let agreement = NewAgreement {
            case_id,
            client_contact_id: None,
            fee_kind,
            amount_cents: (!success).then_some(150_000),
            success_bps: success.then_some(2_000),
            minimum_cents: None,
            hourly_config_id: None,
            contract_reference: None,
            contract_reference_date: None,
            contract_filed_on: None,
            retention_clause: None,
            effective_on,
            previous_fee: PreviousFee { adds, replaced: &[] },
            membership_id: member.id,
            actor_id: admin.id,
        };
        case_fees::create_agreement(firm_id, agreement).await?;
    }
    Ok(())
}

#[laravel::test]
async fn the_assistant_knows_every_fee_that_counts_today(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (case, _) = case_and_client(firm.id).await?;
    agree(firm.id, &admin, case.id).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let tool = "get_case_financial_summary";
    let output = desk.expect("ok", tool, json!({ "legal_case_id": case.id })).await?;

    let rows = output.result["agreements"].as_array().expect("agreements");
    let days: Vec<Value> = rows
        .iter()
        .map(|row| json!([row["fee_kind"], row["in_force"], row["ends_before"]]))
        .collect();
    let expected = [
        json!(["contratual_fixo", false, null]),
        json!(["exito", true, null]),
        json!(["contratual_mensal", true, null]),
        json!(["contratual_mensal", false, "2029-01-01"]),
    ];
    assert_eq!(days, expected);
    Ok(())
}
