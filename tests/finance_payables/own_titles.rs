//! The page of titles says beforehand what the separation of duties will refuse (#519).
use super::{TITLES, account, setup, title};
use crate::common::finance::category;
use crate::common::members::member_with_permissions;
use app::models::{CaseMember, Firm, LegalCase, User};
use app::services::sod::{self, SodRule};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

async fn own_titles(app: &Application, user: &User) -> Value {
    let page = app
        .get(format!("{TITLES}?kind=receber"))
        .acting_as(user)
        .await
        .assert_ok()
        .assert_inertia();
    page.prop("own_titles").expect("own_titles").clone()
}

/// Nobody but this person may handle money in the firm.
async fn leave_alone(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    query!(
        "DELETE FROM profile_permission WHERE permission_id=(SELECT id FROM permissions WHERE key='finance.manage')
              AND profile_id<>(SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id})"
    )
    .delete()
    .await?;
    query!(
        "UPDATE firm_user SET active=false WHERE firm_id={firm_id} AND user_id<>{user_id}
              AND profile_id=(SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id})"
    )
    .update()
    .await?;
    Ok(())
}

/// The firm's administrator, one receivable they created and the address and form of its receipt.
struct Desk {
    firm: Firm,
    admin: User,
    title: i64,
    address: String,
    receipt: Value,
}

async fn desk() -> laravel::Result<Desk> {
    let (firm, admin, _) = setup().await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let bank = account(firm.id, &admin, "Conta corrente").await?;
    let title = title(firm.id, &admin, "receber", revenue, 10_000, "2027-03-31", 1, None, None).await?[0];
    Ok(Desk {
        address: format!("{TITLES}/{title}/baixas"),
        receipt: json!({"account_id":bank,"principal_brl":"100,00","acrescimo_brl":"0,00","desconto_brl":"0,00","paid_on":"2027-03-10"}),
        firm,
        admin,
        title,
    })
}

/// Neither the receipt nor the cancellation of their own title passes.
async fn assert_both_refused(app: &Application, actor: &User, title: i64, receipt: Value) -> laravel::Result<()> {
    let reason = json!({"reason":"Lançado duas vezes"});
    for (page, body) in [("baixas", receipt), ("cancelamentos", reason)] {
        let answer = app
            .post(format!("{TITLES}/{title}/{page}"))
            .acting_as(actor)
            .json(body)
            .await;
        answer.assert_invalid(&["sod"]);
    }
    let status = query!("SELECT status FROM finance_titles WHERE id={title}");
    assert_eq!(status.scalar::<String>().await?.as_deref(), Some("aberto"));
    Ok(())
}

#[laravel::test]
async fn who_created_a_title_is_told_before_the_form(app: Application) -> laravel::Result<()> {
    let Desk {
        firm,
        admin,
        title,
        receipt,
        ..
    } = desk().await?;
    leave_alone(firm.id, admin.id).await?;
    let alone = json!({"title_ids":[title],"alone_ids":[title]});
    assert_eq!(own_titles(&app, &admin).await, alone);
    // Reading the page records nothing: only a refusal and a used exception do.
    let refusals = query!("SELECT count(*) FROM activity_log WHERE firm_id={firm.id} AND action LIKE 'sod.%'");
    assert_eq!(refusals.scalar::<i64>().await?, Some(0));

    // What the page says is what the server does.
    assert_both_refused(&app, &admin, title, receipt).await?;

    let colleague = member_with_permissions(&firm, &["finance.view", "finance.manage"]).await?;
    assert_eq!(own_titles(&app, &colleague).await["title_ids"], json!([]));
    let helped = json!({"title_ids":[title],"alone_ids":[]});
    assert_eq!(own_titles(&app, &admin).await, helped);
    Ok(())
}

#[laravel::test]
async fn a_relaxed_rule_gives_no_warning_and_no_refusal(app: Application) -> laravel::Result<()> {
    let desk = desk().await?;
    let reason = "Escritório com uma pessoa só.";
    sod::relax_rule(desk.firm.id, desk.admin.id, SodRule::FinanceTitleSettle, reason).await?;
    assert_eq!(own_titles(&app, &desk.admin).await["title_ids"], json!([]));
    app.post(&desk.address)
        .acting_as(&desk.admin)
        .json(desk.receipt)
        .await
        .assert_redirect();
    Ok(())
}

/// A colleague who may handle money but may not open the case is no help with its title.
#[laravel::test]
async fn only_who_sees_the_case_of_a_title_counts_as_help(app: Application) -> laravel::Result<()> {
    let desk = desk().await?;
    let (firm, admin) = (desk.firm, desk.admin);
    leave_alone(firm.id, admin.id).await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm.id,
        responsible_user_id: Some(admin.id),
        confidentiality_level: "confidencial",
    })
    .await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let kept = title(
        firm.id,
        &admin,
        "receber",
        revenue,
        5_000,
        "2027-03-31",
        1,
        None,
        Some(case.id),
    )
    .await?[0];
    let colleague = member_with_permissions(&firm, &["finance.view", "finance.manage"]).await?;
    let own = own_titles(&app, &admin).await;
    assert_eq!(own, json!({"title_ids":[desk.title, kept],"alone_ids":[kept]}));

    create!(CaseMember {
        firm_id: firm.id,
        legal_case_id: case.id,
        user_id: colleague.id,
        added_by_id: Some(admin.id)
    })
    .await?;
    assert_eq!(own_titles(&app, &admin).await["alone_ids"], json!([]));
    Ok(())
}
