use super::{TITLES, account, ledger_entry, settle, settlement_of, setup, title};
use crate::common::finance::{category, member_id};
use app::models::{Contact, LegalCase, User};
use app::services::finance;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

async fn pay_title(
    firm_id: i64,
    admin: &User,
    category_id: i64,
    amount_cents: i64,
    due_on: &str,
    installments: u8,
) -> laravel::Result<Vec<i64>> {
    title(
        firm_id,
        admin,
        "pagar",
        category_id,
        amount_cents,
        due_on,
        installments,
        None,
        None,
    )
    .await
}

async fn receivable_title(
    firm_id: i64,
    admin: &User,
    category_id: i64,
    amount_cents: i64,
    due_on: &str,
) -> laravel::Result<Vec<i64>> {
    title(
        firm_id,
        admin,
        "receber",
        category_id,
        amount_cents,
        due_on,
        1,
        None,
        None,
    )
    .await
}

async fn is_overdue(firm_id: i64, id: i64) -> laravel::Result<bool> {
    Ok(finance::titles(firm_id, "receber")
        .await?
        .iter()
        .find(|t| t.id == id)
        .unwrap()
        .overdue)
}

async fn saida_entry(
    firm_id: i64,
    admin: &User,
    account: i64,
    category_id: i64,
    amount_cents: i64,
    occurred_on: &str,
) -> laravel::Result<i64> {
    ledger_entry(
        firm_id,
        admin,
        account,
        category_id,
        amount_cents,
        "saida",
        occurred_on,
        "2027-01-01",
    )
    .await
}

#[laravel::test]
async fn database_triggers_reject_non_open_titles_truncate_and_direct_over_settlement(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let category_id = category(firm.id, "aluguel").await?;
    let member_id = member_id(firm.id, admin.id).await?;
    for (status, reason) in [
        ("quitado", None),
        ("cancelado", Some(laravel::crypt::encrypt_string("Cancelado")?)),
    ] {
        assert!(query!("INSERT INTO finance_titles (firm_id,kind,category_id,description,issued_on,due_on,competence_month,amount_cents,created_by,status,cancellation_reason_encrypted) VALUES ({firm.id},'pagar',{category_id},'invalid status','2027-01-01','2027-02-01','2027-01-01',100,{member_id},{status},{reason})")
            .insert().await.is_err());
    }
    assert!(query!("TRUNCATE finance_titles").statement().await.is_err());
    assert!(query!("TRUNCATE finance_title_settlements").statement().await.is_err());

    let account = account(firm.id, &admin, "DB settlement guard").await?;
    let id = pay_title(firm.id, &admin, category_id, 10_000, "2027-02-15", 1).await?[0];
    settle(firm.id, id, &admin, account, 6_000, 0, 0, "2027-02-01").await?;
    let extra_entry = saida_entry(firm.id, &admin, account, category_id, 5_000, "2027-02-02").await?;
    assert!(query!("INSERT INTO finance_title_settlements (firm_id,title_id,entry_id,principal_cents,acrescimo_cents,desconto_cents,paid_on) VALUES ({firm.id},{id},{extra_entry},5000,0,0,'2027-02-02')")
        .insert().await.is_err());
    Ok(())
}

#[laravel::test]
async fn settlement_reversal_link_must_match_exact_entry_and_cannot_be_prepopulated(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account = account(firm.id, &admin, "Reversal link checks").await?;
    let category_id = category(firm.id, "aluguel").await?;
    let title_id = pay_title(firm.id, &admin, category_id, 10_000, "2027-03-01", 1).await?[0];
    let settlement_entry = settle(firm.id, title_id, &admin, account, 1_000, 0, 0, "2027-02-01").await?;
    let settlement_id = settlement_of(firm.id, settlement_entry).await?;

    let plain_entry = saida_entry(firm.id, &admin, account, category_id, 300, "2027-02-02").await?;
    assert!(query!("UPDATE finance_title_settlements SET reversed_by_entry_id={plain_entry} WHERE firm_id={firm.id} AND id={settlement_id}")
        .update().await.is_err());

    let unrelated_original = saida_entry(firm.id, &admin, account, category_id, 400, "2027-02-03").await?;
    let wrong_reversal = finance::reverse_entry(
        firm.id,
        unrelated_original,
        "Correção sem vínculo a título",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-02-04",
    )
    .await?;
    assert!(query!("UPDATE finance_title_settlements SET reversed_by_entry_id={wrong_reversal} WHERE firm_id={firm.id} AND id={settlement_id}")
        .update().await.is_err());

    let unused_entry = saida_entry(firm.id, &admin, account, category_id, 1_000, "2027-02-05").await?;
    assert!(query!("INSERT INTO finance_title_settlements (firm_id,title_id,entry_id,principal_cents,acrescimo_cents,desconto_cents,paid_on,reversed_by_entry_id) VALUES ({firm.id},{title_id},{unused_entry},1000,0,0,'2027-02-05',{wrong_reversal})")
        .insert().await.is_err());
    Ok(())
}

#[laravel::test]
async fn category_and_account_rules_and_overdue_use_sao_paulo_date(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account = account(firm.id, &admin, "Inativa").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let id = receivable_title(firm.id, &admin, revenue, 5_000, "2027-03-01").await?[0];
    let rental = category(firm.id, "aluguel").await?;
    assert!(
        receivable_title(firm.id, &admin, rental, 5_000, "2027-03-01")
            .await
            .is_err()
    );
    query!("UPDATE finance_accounts SET active=false WHERE firm_id={firm.id} AND id={account}")
        .update()
        .await?;
    assert!(
        settle(firm.id, id, &admin, account, 1_000, 0, 0, "2027-03-01")
            .await
            .is_err()
    );
    app.travel_to("2027-03-02T02:00:00Z".parse::<Timestamp>()?);
    assert!(!is_overdue(firm.id, id).await?);
    app.travel_to("2027-03-02T03:00:00Z".parse::<Timestamp>()?);
    assert!(is_overdue(firm.id, id).await?);
    Ok(())
}

async fn assert_transfer_and_third_party_categories_rejected(firm_id: i64, admin: &User) -> laravel::Result<()> {
    for (kind, code) in [
        ("pagar", "transferencia_contas"),
        ("receber", "transferencia_contas"),
        ("pagar", "valores_terceiros"),
        ("receber", "valores_terceiros"),
    ] {
        assert!(
            title(
                firm_id,
                admin,
                kind,
                category(firm_id, code).await?,
                100,
                "2027-03-01",
                1,
                None,
                None,
            )
            .await
            .is_err()
        );
    }
    Ok(())
}

#[laravel::test]
async fn titles_reject_zero_value_installments_and_incompatible_finance_categories(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let payable_category = category(firm.id, "aluguel").await?;
    assert!(
        pay_title(firm.id, &admin, payable_category, 1, "2027-03-01", 2)
            .await
            .is_err()
    );
    let single = pay_title(firm.id, &admin, payable_category, 1, "2027-03-01", 1).await?;
    assert_eq!(single.len(), 1);
    assert!(
        pay_title(firm.id, &admin, payable_category, 100, "2027-03-01", 61)
            .await
            .is_err()
    );

    assert_transfer_and_third_party_categories_rejected(firm.id, &admin).await?;

    let response = app
        .post(TITLES)
        .acting_as(&admin)
        .json(json!({"kind":"pagar","category_id":payable_category,"description":"Parcela mínima","issued_on":"2027-01-01","due_on":"2027-03-01","competence_month":"2027-01-01","amount_brl":"0,01","installments":2}))
        .await;
    response.assert_status(422);
    assert!(
        response
            .text()
            .contains("O valor total deve permitir pelo menos R$ 0,01 em cada parcela.")
    );
    Ok(())
}

async fn assert_reversal_links(
    firm_id: i64,
    reversal_id: i64,
    (contact_id, case_id): (i64, i64),
) -> laravel::Result<()> {
    let reversal_link = query!(
        "SELECT contact_id,legal_case_id FROM finance_entry_links WHERE firm_id={firm_id} AND entry_id={reversal_id}"
    )
    .select_one_as::<(Option<i64>, Option<i64>)>()
    .await?
    .unwrap();
    assert_eq!(reversal_link, (Some(contact_id), Some(case_id)));
    Ok(())
}

async fn assert_reversal_audit(
    firm_id: i64,
    title_id: i64,
    settlement_id: i64,
    reversal_id: i64,
) -> laravel::Result<()> {
    let audit = query!("SELECT action,metadata FROM activity_log WHERE firm_id={firm_id} AND action='finance.title.settlement_reversed' AND subject_id={title_id}")
        .select_one_as::<(String,serde_json::Value)>().await?.unwrap();
    assert_eq!(
        audit,
        (
            "finance.title.settlement_reversed".to_owned(),
            json!({
                "kind":"receber","settlement_id":settlement_id,"reversal_entry_id":reversal_id
            })
        )
    );
    Ok(())
}

#[laravel::test]
async fn undo_audits_exact_metadata_and_copies_both_title_links(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account = account(firm.id, &admin, "Estorno com links").await?;
    let contact = create!(Contact::factory(){firm_id:firm.id,name:"Contato do título"}).await?;
    let legal_case = create!(LegalCase::factory(){firm_id:firm.id,title:"Caso ligado ao título"}).await?;
    let title_id = title(
        firm.id,
        &admin,
        "receber",
        category(firm.id, "honorarios_contratuais").await?,
        2_000,
        "2027-03-01",
        1,
        Some(contact.id),
        Some(legal_case.id),
    )
    .await?[0];
    let entry_id = settle(firm.id, title_id, &admin, account, 2_000, 0, 0, "2027-02-01").await?;
    let settlement_id = settlement_of(firm.id, entry_id).await?;
    let reversal_id = finance::undo_title_settlement(
        firm.id,
        settlement_id,
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-02-02",
    )
    .await?;
    assert_eq!(
        query!("SELECT reverses_entry_id FROM finance_entries WHERE firm_id={firm.id} AND id={reversal_id}")
            .scalar::<i64>()
            .await?,
        Some(entry_id)
    );
    assert_reversal_links(firm.id, reversal_id, (contact.id, legal_case.id)).await?;
    assert_reversal_audit(firm.id, title_id, settlement_id, reversal_id).await?;
    Ok(())
}
