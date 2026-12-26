//! A statement keeps a fee by a clause of any agreement in force on the day of the transfer (#519, ADR 0099).
use super::authorization::create_with_agreement_and_titles;
use super::expenses::statement_for;
use super::*;
use crate::common::members::member_with_permissions;

async fn agree(
    c: &Ctx<'_>,
    case_id: i64,
    (fee_kind, effective_on): (&str, &str),
    (adds, replaced): (Option<bool>, &[i32]),
) -> laravel::Result<i64> {
    let success = fee_kind == "exito";
    let agreement = case_fees::NewAgreement {
        case_id,
        client_contact_id: Some(c.contact),
        fee_kind,
        amount_cents: (!success).then_some(150_000),
        success_bps: success.then_some(2_000),
        minimum_cents: None,
        hourly_config_id: None,
        contract_reference: Some("Contrato 7"),
        contract_reference_date: Some(effective_on),
        contract_filed_on: Some(effective_on),
        retention_clause: Some("O cliente autoriza a retenção deste honorário."),
        effective_on,
        previous_fee: case_fees::PreviousFee { adds, replaced },
        membership_id: c.member_id,
        actor_id: c.admin.id,
    };
    case_fees::create_agreement(c.firm_id, agreement).await
}

/// The ids of a retainer, a success fee on top of it, and then another retainer in the place of the first one.
async fn three_agreements(c: &Ctx<'_>, case_id: i64) -> laravel::Result<[i64; 3]> {
    let monthly = agree(c, case_id, ("contratual_mensal", "2027-01-01"), (None, &[])).await?;
    let success = agree(c, case_id, ("exito", "2027-02-01"), (None, &[])).await?;
    let next = agree(c, case_id, ("contratual_mensal", "2027-06-01"), (Some(false), &[1])).await?;
    Ok([monthly, success, next])
}

async fn context(admin: &User, (firm_id, member_id): (i64, i64)) -> laravel::Result<Ctx<'_>> {
    Ok(Ctx {
        firm_id,
        admin,
        member_id,
        contact: client(firm_id, "Cliente com dois honorários").await?,
        holding: account(firm_id, admin, "transitoria_terceiros", "Custódia").await?,
        office: account(firm_id, admin, "banco", "Conta do escritório").await?,
        destination: account(firm_id, admin, "banco", "Conta do cliente").await?,
    })
}

#[laravel::test]
async fn the_page_offers_every_agreement_with_its_days(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let c = context(&admin, (firm.id, member_id)).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(c.contact) }).await?;
    let [monthly, success, next] = three_agreements(&c, case.id).await?;

    let page = app.get(PATH).acting_as(&admin).await.assert_ok().assert_inertia();
    let offered = page.prop("retention_agreements").unwrap().as_array().unwrap().clone();
    let own = offered.iter().filter(|row| row["legal_case_id"] == case.id);
    let days: Vec<_> = own
        .map(|row| json!([row["id"], row["fee_kind"], row["valid_from"], row["valid_until"]]))
        .collect();
    let expected = [
        json!([next, "contratual_mensal", "2027-06-01", null]),
        json!([success, "exito", "2027-02-01", null]),
        json!([monthly, "contratual_mensal", "2027-01-01", "2027-06-01"]),
    ];
    assert_eq!(days, expected);
    Ok(())
}

#[laravel::test]
async fn each_fee_in_force_can_be_kept_and_an_ended_one_cannot(_: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let c = context(&admin, (firm.id, member_id)).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(c.contact) }).await?;
    let [monthly, success, next] = three_agreements(&c, case.id).await?;
    let mut receipts = Vec::new();
    for _ in 0..3 {
        receipts.push(c.fund(Some(case.id), "2027-05-10", 10_000).await?);
    }
    create_with_agreement_and_titles(&c, monthly, &receipts[..1], "2027-05-20", "TRF mensal").await?;
    create_with_agreement_and_titles(&c, success, &receipts[1..2], "2027-06-20", "TRF êxito").await?;
    let ended = create_with_agreement_and_titles(&c, monthly, &receipts[2..], "2027-06-01", "TRF tarde").await;
    let ended = format!("{:?}", ended.expect_err("the first retainer ended"));
    assert!(ended.contains("não está em vigor na data do repasse"), "{ended}");
    let early = create_with_agreement_and_titles(&c, next, &receipts[2..], "2027-05-31", "TRF cedo").await;
    let early = format!("{:?}", early.expect_err("the second retainer did not begin yet"));
    assert!(early.contains("não está em vigor na data do repasse"), "{early}");
    create_with_agreement_and_titles(&c, next, &receipts[2..], "2027-06-01", "TRF nova mensal").await?;
    Ok(())
}

/// What the page sends for one receipt and one agreement, with `fees` over it.
fn statement_form(c: &Ctx<'_>, (receipt, agreement): (i64, i64), fees: &serde_json::Value) -> serde_json::Value {
    let mut form = json!({
        "receipt_ids":[receipt],"authorization_id":null,"case_fee_agreement_id":agreement,"fee_cents":"5000",
        "expense_ids":[],"tax_cents":"0","holding_account_id":c.holding,"firm_account_id":c.office,
        "destination_account_id":c.destination,"transferred_on":"2027-05-20","proof_reference":"TRF-7"
    });
    let fees = fees.as_object().expect("fields").clone();
    form.as_object_mut().expect("fields").extend(fees);
    form
}

/// The page sends the agreement and the invoiced fees by their ids (#519).
#[laravel::test]
async fn the_form_keeps_a_fee_by_an_agreement_or_an_invoice(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let c = context(&admin, (firm.id, member_id)).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(c.contact) }).await?;
    let [monthly, ..] = three_agreements(&c, case.id).await?;
    // Whoever wrote the agreement down may not release the money.
    let releases = member_with_permissions(&firm, &["finance.view", "finance.manage"]).await?;
    let post = async |receipt: i64, fees: serde_json::Value| {
        app.post(format!("{PATH}/prestacoes"))
            .acting_as(&releases)
            .json(statement_form(&c, (receipt, monthly), &fees))
            .await
    };
    let own = json!({"fee_case_id":case.id,"fee_target":"nenhum","confirm_free_standing_fee_retention":true});
    let receipt = c.fund(Some(case.id), "2027-05-10", 10_000).await?;
    post(receipt, own).await.assert_redirect();

    // From here on an invoiced fee is open: the page asks for it.
    let (_, invoiced) = invoice_fee_title(firm.id, c.contact, case.id, member_id, admin.id).await?;
    let receipt = c.fund(Some(case.id), "2027-05-10", 10_000).await?;
    post(receipt, json!({"fee_title_ids":[invoiced]}))
        .await
        .assert_redirect();

    let receipt = c.fund(Some(case.id), "2027-05-10", 10_000).await?;
    post(receipt, json!({"fee_title_ids":[999_999]}))
        .await
        .assert_status(404);
    post(receipt, json!({"case_fee_agreement_id":999_999}))
        .await
        .assert_status(404);
    let statements = query!("SELECT count(*) FROM client_fund_statements WHERE firm_id={firm.id}");
    assert_eq!(statements.scalar::<i64>().await?, Some(2));
    Ok(())
}

const UNNUMBERED: &str = "Inventário ainda sem número";

/// A case without a number, with fees and a statement: (case, statement).
async fn unnumbered_case(c: &Ctx<'_>) -> laravel::Result<(i64, i64)> {
    let (firm_id, contact_id) = (c.firm_id, Some(c.contact));
    let case = create!(LegalCase::factory() { firm_id, contact_id, title: UNNUMBERED, case_number: None }).await?;
    three_agreements(c, case.id).await?;
    let money = c.fund(Some(case.id), "2027-05-10", 10_000).await?;
    let (accounts, day) = ((c.holding, c.office), "2027-05-20");
    let statement = statement_for(firm_id, c.admin, c.member_id, accounts, &[money], &[], day, "TRF-9").await?;
    Ok((case.id, statement))
}

/// "Processo restrito" is for a case that the person may not see. One without a number yet has its title.
#[laravel::test]
async fn a_case_without_a_number_has_its_title(app: Application) -> laravel::Result<()> {
    let (firm, admin, member_id) = setup().await?;
    let c = context(&admin, (firm.id, member_id)).await?;
    let (case, statement) = unnumbered_case(&c).await?;

    let page = app.get(PATH).acting_as(&admin).await.assert_ok().assert_inertia();
    for list in ["cases", "retention_agreements", "receipts", "fee_choices"] {
        let rows = page.prop(list).unwrap().as_array().unwrap().clone();
        let own = rows
            .iter()
            .find(|row| [&row["id"], &row["legal_case_id"], &row["case_id"]].contains(&&json!(case)));
        let own = own.expect(list);
        let name = own.get("case_reference").or(own.get("reference"));
        assert_eq!(name, Some(&json!(UNNUMBERED)), "{list}");
    }
    let file = app.get(format!("{PATH}/prestacoes.csv")).acting_as(&admin).await;
    assert!(file.text().contains(UNNUMBERED), "{}", file.text());
    // The client reads a number and never the firm's own title of the case.
    for (path, name) in [("", json!(UNNUMBERED)), ("/imprimir", json!(null))] {
        app.get(format!("{PATH}/prestacoes/{statement}{path}"))
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("items.0.case_reference", name);
    }
    Ok(())
}
