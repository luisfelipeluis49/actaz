use super::setup;
use crate::common::finance::category;
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const UNCLEAR: &str = "Informe um valor em reais, como 1.500,00.";
const YEAR: &str = "Informe um ano entre 1900 e 2200.";
const COPY: &str = "/erp/financeiro/orcamento/copias";
/// Source year, target year and adjustment of a copy, then the field and words of its refusal.
const REFUSED_COPIES: [(i64, i64, i64, &str, &str); 7] = [
    (2027, 2027, 0, "to_year", "Escolha um ano diferente do ano copiado."),
    (2026, 2028, 0, "from_year", "Não há orçamento salvo nesse ano."),
    (0, 2028, 0, "from_year", "Escolha um ano com orçamento salvo."),
    (2027, 0, 0, "to_year", YEAR),
    (2027, 99_999, 0, "to_year", YEAR),
    (
        2027,
        2028,
        9_000_000_000,
        "adjustment_bps",
        "Informe um ajuste entre -100% e 1.000%.",
    ),
    (
        2027,
        2028,
        100_001,
        "adjustment_bps",
        "Informe um ajuste entre -100% e 1.000%.",
    ),
];

fn line(category_id: i64, month: i16, planned_cents: &str) -> Value {
    json!({"category_id":category_id,"month":month,"planned_cents":planned_cents})
}

#[laravel::test]
async fn each_refused_budget_value_is_named_and_nothing_is_saved(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let rent = category(firm.id, "aluguel").await?;
    let personal = category(firm.id, "despesa_pessoal").await?;
    let lines = json!([
        line(rent, 1, "100"),
        line(rent, 2, "-1"),
        line(rent, 3, "1,5"),
        line(rent, 4, "99999999999999999999"),
    ]);
    app.post("/erp/financeiro/orcamento")
        .acting_as(&admin)
        .json(json!({"year":2027,"lines":lines}))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[
            ("lines.1.planned_cents", "O valor planejado não pode ser negativo."),
            ("lines.2.planned_cents", UNCLEAR),
            ("lines.3.planned_cents", "Valor alto demais."),
        ]);
    app.post("/erp/financeiro/orcamento")
        .acting_as(&admin)
        .json(json!({"year":2027,"lines":[line(rent, 1, "100"), line(personal, 1, "100")]}))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[("lines.1.planned_cents", "Esta categoria não aceita orçamento.")]);
    app.post("/erp/financeiro/orcamento")
        .acting_as(&admin)
        .json(json!({"year":1800,"lines":[line(rent, 1, "100")]}))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[("year", YEAR)]);
    let saved = query!("SELECT count(*) FROM finance_budgets WHERE firm_id={firm.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(saved, Some(0));
    Ok(())
}

#[laravel::test]
async fn each_refused_budget_copy_is_named_at_its_field(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let rent = category(firm.id, "aluguel").await?;
    app.post("/erp/financeiro/orcamento")
        .acting_as(&admin)
        .json(json!({"year":2027,"lines":[line(rent, 1, "100")]}))
        .await
        .assert_redirect_to("/erp/financeiro/orcamento?year=2027");
    for (from_year, to_year, adjustment_bps, field, message) in REFUSED_COPIES {
        app.post(COPY)
            .acting_as(&admin)
            .json(json!({"from_year":from_year,"to_year":to_year,"adjustment_bps":adjustment_bps}))
            .await
            .assert_status(422)
            .assert_invalid_messages(&[(field, message)]);
    }
    let copy = json!({"from_year":2027,"to_year":2028,"adjustment_bps":0});
    app.post(COPY)
        .acting_as(&admin)
        .json(copy.clone())
        .await
        .assert_redirect_to("/erp/financeiro/orcamento?year=2028");
    app.post(COPY)
        .acting_as(&admin)
        .json(copy)
        .await
        .assert_status(422)
        .assert_invalid_messages(&[("to_year", "Esse ano já tem um orçamento. Escolha outro ano.")]);
    Ok(())
}
