use super::{account, assert_title_status, settle, settlement_of, setup, title};
use crate::common::finance::{category, member_id};
use app::models::{Firm, User};
use app::services::finance;
use laravel::crypt::Encrypted;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn installments_split_remainder_first_and_follow_cc132_months(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let ids = title(
        firm.id,
        &admin,
        "pagar",
        category(firm.id, "aluguel").await?,
        100_000,
        "2027-01-31",
        3,
        None,
        None,
    )
    .await?;
    let first_id = ids[0];
    let rows=query!("SELECT amount_cents,due_on::text,installment_index,installment_total FROM finance_titles WHERE firm_id={firm.id} AND installment_group_id=(SELECT installment_group_id FROM finance_titles WHERE id={first_id}) ORDER BY installment_index")
        .select_as::<(i64,String,i16,i16)>().await?;
    assert_eq!(
        rows.iter().map(|r| r.0).collect::<Vec<_>>(),
        vec![33_334, 33_333, 33_333]
    );
    assert_eq!(
        rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        vec!["2027-01-31", "2027-03-01", "2027-04-01"]
    );
    assert_eq!(rows.iter().map(|r| r.2).collect::<Vec<_>>(), vec![1, 2, 3]);
    assert!(rows.iter().all(|r| r.3 == 3));
    Ok(())
}

/// Settles part of a title, then checks the reversal route, the guard trigger and the audit.
async fn assert_partial_settlement_rules(
    app: &Application,
    admin: &User,
    firm_id: i64,
    first: i64,
    id: i64,
) -> laravel::Result<()> {
    app.post(format!("/erp/financeiro/lancamentos/{first}/estornos"))
        .acting_as(&admin)
        .json(json!({"reason":"Ajuste","occurred_on":"2027-02-03"}))
        .await
        .assert_status(422);
    let original = query!("SELECT account_id,category_id,amount_cents,direction,occurred_on::text,competence_month::text,created_by FROM finance_entries WHERE firm_id={firm_id} AND id={first}")
        .select_one_as::<(i64,i64,i64,String,String,String,i64)>().await?.unwrap();
    let reverse_direction = if original.3 == "entrada" { "saida" } else { "entrada" };
    let reversal_reason = laravel::crypt::encrypt_string("Ajuste")?;
    assert!(query!("INSERT INTO finance_entries (firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by,reverses_entry_id,reversal_reason_encrypted) VALUES ({firm_id},{original.0},{original.1},{original.2},{reverse_direction},{original.4},{original.5},'directo',{original.6},{first},{reversal_reason})")
        .insert().await.is_err());
    let settlement_audit=query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND action='finance.title.settled' AND subject_id={id}").scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(settlement_audit, json!({"kind":"receber"}));
    assert_title_status(firm_id, id, "parcial").await?;
    assert_eq!(
        query!("SELECT amount_cents FROM finance_entries WHERE firm_id={firm_id} AND id={first}")
            .scalar::<i64>()
            .await?,
        Some(4_400)
    );
    Ok(())
}

async fn assert_full_settlement_locks_the_title(
    firm_id: i64,
    admin: &User,
    account: i64,
    id: i64,
) -> laravel::Result<i64> {
    let second = settle(firm_id, id, admin, account, 6_000, 0, 0, "2027-02-02").await?;
    assert_title_status(firm_id, id, "quitado").await?;
    assert!(
        query!("UPDATE finance_titles SET status='parcial' WHERE firm_id={firm_id} AND id={id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        finance::cancel_title(firm_id, id, "não deve cancelar", admin.id)
            .await
            .is_err()
    );
    assert!(finance::cancel_title(firm_id, id, "  ", admin.id).await.is_err());
    Ok(second)
}

async fn undo_both_settlements(
    firm_id: i64,
    admin: &User,
    id: i64,
    (first, second): (i64, i64),
) -> laravel::Result<()> {
    let settlement_id = settlement_of(firm_id, second).await?;
    finance::undo_title_settlement(
        firm_id,
        settlement_id,
        member_id(firm_id, admin.id).await?,
        admin.id,
        "2027-02-03",
    )
    .await?;
    assert_title_status(firm_id, id, "parcial").await?;
    let first_settlement = settlement_of(firm_id, first).await?;
    finance::undo_title_settlement(
        firm_id,
        first_settlement,
        member_id(firm_id, admin.id).await?,
        admin.id,
        "2027-02-04",
    )
    .await?;
    assert_title_status(firm_id, id, "aberto").await?;
    Ok(())
}

async fn assert_cancelled_title_is_immutable(firm_id: i64, admin: &User, id: i64) -> laravel::Result<()> {
    finance::cancel_title(firm_id, id, "Contrato encerrado", admin.id).await?;
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND action='finance.title.cancelled' AND subject_id={id}")
            .scalar::<serde_json::Value>().await?,
        Some(json!({"kind":"receber"}))
    );
    assert_eq!(
        query!("SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id={firm_id} AND id={id}")
            .scalar::<Encrypted<String>>()
            .await?
            .map(|value| value.as_str().to_owned())
            .as_deref(),
        Some("Contrato encerrado")
    );
    assert_title_rows_are_immutable(firm_id, admin, id).await
}

async fn assert_title_rows_are_immutable(firm_id: i64, admin: &User, id: i64) -> laravel::Result<()> {
    assert!(
        query!("DELETE FROM finance_titles WHERE firm_id={firm_id} AND id={id}")
            .delete()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE finance_titles SET amount_cents=1 WHERE firm_id={firm_id} AND id={id}")
            .update()
            .await
            .is_err()
    );
    let payable_category = category(firm_id, "aluguel").await?;
    assert!(
        query!("UPDATE finance_titles SET kind='pagar' WHERE firm_id={firm_id} AND id={id}")
            .update()
            .await
            .is_err()
    );
    let other_firm_id = create!(Firm::factory(){name:"Firma immutable"}).await?.id;
    assert!(
        query!("UPDATE finance_titles SET firm_id={other_firm_id} WHERE firm_id={firm_id} AND id={id}")
            .update()
            .await
            .is_err()
    );
    assert_unsettled_payable_cannot_be_deleted(firm_id, admin, payable_category).await
}

async fn assert_unsettled_payable_cannot_be_deleted(
    firm_id: i64,
    admin: &User,
    payable_category: i64,
) -> laravel::Result<()> {
    let no_settlement = title(
        firm_id,
        admin,
        "pagar",
        payable_category,
        100,
        "2027-05-01",
        1,
        None,
        None,
    )
    .await?[0];
    assert!(
        query!("DELETE FROM finance_titles WHERE firm_id={firm_id} AND id={no_settlement}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn partial_full_settlement_status_extra_discount_and_undo_are_atomic(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account = account(firm.id, &admin, "Baixas").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let id = title(firm.id, &admin, "receber", revenue, 10_000, "2027-02-15", 1, None, None).await?[0];
    let first = settle(firm.id, id, &admin, account, 4_000, 500, 100, "2027-02-01").await?;
    assert_partial_settlement_rules(&app, &admin, firm.id, first, id).await?;
    let second = assert_full_settlement_locks_the_title(firm.id, &admin, account, id).await?;
    undo_both_settlements(firm.id, &admin, id, (first, second)).await?;
    assert_cancelled_title_is_immutable(firm.id, &admin, id).await
}

#[laravel::test]
async fn over_settlement_is_rejected_even_when_requests_race(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account = account(firm.id, &admin, "Concorrência").await?;
    let id = title(
        firm.id,
        &admin,
        "pagar",
        category(firm.id, "aluguel").await?,
        10_000,
        "2027-02-15",
        1,
        None,
        None,
    )
    .await?[0];
    let (a, b) = tokio::join!(
        settle(firm.id, id, &admin, account, 6_000, 0, 0, "2027-02-01"),
        settle(firm.id, id, &admin, account, 6_000, 0, 0, "2027-02-01")
    );
    assert_ne!(a.is_ok(), b.is_ok());
    assert_eq!(query!("SELECT COALESCE(sum(principal_cents),0)::bigint FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?,Some(6_000));
    Ok(())
}

#[laravel::test]
async fn concurrent_firm_title_settlements_do_not_upgrade_shared_firm_locks(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, &admin, "Firm lock order").await?;
    let category_id = category(firm.id, "aluguel").await?;
    let first = title(
        firm.id,
        &admin,
        "pagar",
        category_id,
        5_000,
        "2027-03-01",
        1,
        None,
        None,
    )
    .await?[0];
    let second = title(
        firm.id,
        &admin,
        "pagar",
        category_id,
        7_000,
        "2027-03-01",
        1,
        None,
        None,
    )
    .await?[0];
    let (first_result, second_result) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(
            settle(firm.id, first, &admin, account_id, 5_000, 0, 0, "2027-03-02"),
            settle(firm.id, second, &admin, account_id, 7_000, 0, 0, "2027-03-02"),
        )
    })
    .await
    .expect("firm-first settlement locks must not deadlock");
    assert!(first_result.is_ok());
    assert!(second_result.is_ok());
    Ok(())
}

#[laravel::test]
async fn settlement_rejects_nonpositive_net_amount(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account = account(firm.id, &admin, "Baixa líquida").await?;
    let id = title(
        firm.id,
        &admin,
        "receber",
        category(firm.id, "honorarios_contratuais").await?,
        1_000,
        "2027-03-01",
        1,
        None,
        None,
    )
    .await?[0];
    assert!(
        settle(firm.id, id, &admin, account, 1_000, 0, 1_000, "2027-02-01")
            .await
            .is_err()
    );
    Ok(())
}
