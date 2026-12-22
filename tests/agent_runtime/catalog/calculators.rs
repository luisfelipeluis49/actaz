//! The calculator tools: the page's own worked examples, formatted, and its own messages for a wrong input.

use super::{Desk, setup_firm_and_admin};
use crate::common::members::member_with_permissions;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

#[laravel::test]
async fn fees_and_installments_follow_the_calculator(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let desk = Desk::open(&firm, &admin).await?;

    let fee = desk
        .expect(
            "ok",
            "calcular_honorarios",
            json!({ "base": "R$ 12.345,00", "percent": "12,5" }),
        )
        .await?;
    assert_eq!(fee.result["fee"], "R$ 1.543,13");
    assert_eq!(fee.result["base"], "R$ 12.345,00");
    assert_eq!(fee.result["source_ref"], "calculadora:0");
    assert_eq!(fee.citations[0].href, "/erp/juridico/calculadoras");

    let sac = json!({ "principal": "12.000,00", "months": 12, "rate": "1", "system": "sac" });
    let plan = desk.expect("ok", "calcular_parcelas", sac).await?.result;
    assert_eq!(
        (&plan["first_installment"], &plan["last_installment"]),
        (&json!("R$ 1.120,00"), &json!("R$ 1.010,00"))
    );
    assert_eq!(
        (&plan["total_interest"], &plan["total_paid"]),
        (&json!("R$ 780,00"), &json!("R$ 12.780,00"))
    );

    let price = json!({ "principal": "1.200,00", "months": 12, "rate": "0" });
    let plan = desk.expect("ok", "calcular_parcelas", price).await?.result;
    assert_eq!(
        (&plan["system"], &plan["first_installment"]),
        (&json!("price"), &json!("R$ 100,00"))
    );
    Ok(())
}

#[laravel::test]
async fn severance_lists_its_items_and_premises(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let desk = Desk::open(&firm, &admin).await?;
    let arguments = json!({
        "salary": "3.000,00",
        "admission": "2020-03-10",
        "dismissal": "2026-12-20",
        "fgts_balance": "20.000,00",
    });
    let result = desk
        .expect("ok", "calcular_verbas_rescisorias", arguments)
        .await?
        .result;
    assert_eq!(result["total"], "R$ 21.416,67");
    assert_eq!(result["contract_end_with_notice"], "2027-02-03");
    let notice = json!({ "item": "aviso_previo", "quantity": 45, "unit": "days", "amount": "R$ 4.500,00" });
    assert_eq!(result["items"][1], notice);
    assert!(
        result["premises"]
            .as_str()
            .is_some_and(|text| text.contains("sem justa causa"))
    );
    assert!(result["note"].as_str().is_some_and(|text| text.contains("Simulação")));
    Ok(())
}

fn wrong_inputs() -> Vec<(&'static str, Value)> {
    let severance =
        |salary: &str, admission: &str| json!({ "salary": salary, "admission": admission, "dismissal": "2026-12-20" });
    vec![
        ("calcular_honorarios", json!({})),
        ("calcular_honorarios", json!({ "base": "10000.00", "percent": "20" })),
        ("calcular_honorarios", json!({ "base": 1000, "percent": "20" })),
        ("calcular_honorarios", json!({ "base": "1.000,00", "percent": "101" })),
        ("calcular_parcelas", json!({ "principal": "1.000,00", "rate": "1" })),
        (
            "calcular_parcelas",
            json!({ "principal": "1.000,00", "months": 361, "rate": "1" }),
        ),
        (
            "calcular_parcelas",
            json!({ "principal": "1.000,00", "months": 12, "rate": "11" }),
        ),
        (
            "calcular_parcelas",
            json!({ "principal": "1.000,00", "months": 12, "rate": "1", "system": "gauss" }),
        ),
        ("calcular_verbas_rescisorias", severance("0", "2020-03-10")),
        ("calcular_verbas_rescisorias", severance("3.000,00", "2027-01-01")),
        ("calcular_verbas_rescisorias", severance("3.000,00", "10/03/2020")),
    ]
}

#[laravel::test]
async fn wrong_inputs_and_a_missing_permission_are_answered(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let desk = Desk::open(&firm, &admin).await?;
    for (tool, arguments) in wrong_inputs() {
        let output = desk.expect("error", tool, arguments).await?;
        assert!(
            output.result["error"].as_str().is_some_and(|text| !text.is_empty()),
            "{tool} says what is wrong"
        );
    }

    let outsider = member_with_permissions(&firm, &["agentes.usar", "finance.view"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    for tool in [
        "calcular_honorarios",
        "calcular_parcelas",
        "calcular_verbas_rescisorias",
    ] {
        desk.expect("denied", tool, json!({})).await?;
    }
    Ok(())
}
