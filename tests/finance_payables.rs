use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, ProfilePermission, User};
use app::seeders;
use app::services::{contact_merge, crm_retention, finance};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

const OLD_KEY: &str = "fin-prev-key-1234567890123456789";
const TITLES: &str = "/erp/financeiro/titulos";

async fn setup(app: &Application) -> laravel::Result<(Firm, User, User)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let supervised = user("supervisionado").await?;
    Ok((firm, admin, supervised))
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn member(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn account(firm_id: i64, actor: &User, label: &str) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: label,
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: actor.id,
        },
    )
    .await
}

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code={code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

#[allow(clippy::too_many_arguments)]
async fn title(
    firm_id: i64,
    actor: &User,
    kind: &str,
    category_id: i64,
    amount: i64,
    due: &str,
    installments: u8,
    contact_id: Option<i64>,
    legal_case_id: Option<i64>,
) -> laravel::Result<Vec<i64>> {
    finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind,
            category_id,
            default_account_id: None,
            contact_id,
            legal_case_id,
            description: "Título de teste",
            document_number: Some("DOC-47"),
            issued_on: "2027-01-01",
            due_on: due,
            competence_month: "2027-01-01",
            amount_cents: amount,
            installments,
            created_by: member(firm_id, actor.id).await?,
            audit_user_id: actor.id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn settle(
    firm_id: i64,
    title_id: i64,
    actor: &User,
    account_id: i64,
    principal: i64,
    extra: i64,
    discount: i64,
    paid_on: &str,
) -> laravel::Result<i64> {
    finance::settle_title(
        firm_id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: principal,
            acrescimo_cents: extra,
            desconto_cents: discount,
            paid_on,
            created_by: member(firm_id, actor.id).await?,
            audit_user_id: actor.id,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn ledger_entry(
    firm_id: i64,
    actor: &User,
    account_id: i64,
    category_id: i64,
    amount: i64,
    direction: &str,
    occurred_on: &str,
    competence_month: &str,
) -> laravel::Result<i64> {
    finance::create_entry(
        firm_id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents: amount,
            direction,
            occurred_on,
            competence_month,
            description: "Lançamento de teste",
            contact_id: None,
            legal_case_id: None,
            created_by: member(firm_id, actor.id).await?,
            audit_user_id: actor.id,
        },
    )
    .await
}

async fn grant_finance(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    let profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm_id} AND user_id={user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    for key in ["finance.view", "finance.manage"] {
        let permission = query!("SELECT id FROM permissions WHERE key={key}")
            .scalar::<i64>()
            .await?
            .unwrap();
        if !query!(
            "SELECT EXISTS(SELECT 1 FROM profile_permission WHERE profile_id={profile} AND permission_id={permission})"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false)
        {
            create!(ProfilePermission {
                profile_id: profile,
                permission_id: permission
            })
            .await?;
        }
    }
    Ok(())
}

#[laravel::test]
async fn installments_split_remainder_first_and_follow_cc132_months(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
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

#[laravel::test]
async fn partial_full_settlement_status_extra_discount_and_undo_are_atomic(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account = account(firm.id, &admin, "Baixas").await?;
    let id = title(
        firm.id,
        &admin,
        "receber",
        category(firm.id, "honorarios_contratuais").await?,
        10_000,
        "2027-02-15",
        1,
        None,
        None,
    )
    .await?[0];
    let first = settle(firm.id, id, &admin, account, 4_000, 500, 100, "2027-02-01").await?;
    app.post(format!("/erp/financeiro/lancamentos/{first}/estornos"))
        .acting_as(&admin)
        .json(json!({"reason":"Ajuste","occurred_on":"2027-02-03"}))
        .await
        .assert_status(422);
    let original = query!("SELECT account_id,category_id,amount_cents,direction,occurred_on::text,competence_month::text,created_by FROM finance_entries WHERE firm_id={firm.id} AND id={first}")
        .select_one_as::<(i64,i64,i64,String,String,String,i64)>().await?.unwrap();
    let reverse_direction = if original.3 == "entrada" { "saida" } else { "entrada" };
    let reversal_reason = laravel::crypt::encrypt_string("Ajuste")?;
    assert!(query!("INSERT INTO finance_entries (firm_id,account_id,category_id,amount_cents,direction,occurred_on,competence_month,description,created_by,reverses_entry_id,reversal_reason_encrypted) VALUES ({firm.id},{original.0},{original.1},{original.2},{reverse_direction},{original.4},{original.5},'directo',{original.6},{first},{reversal_reason})")
        .insert().await.is_err());
    let settlement_audit=query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.title.settled' AND subject_id={id}").scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(settlement_audit, json!({"kind":"receber"}));
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("parcial")
    );
    assert_eq!(
        query!("SELECT amount_cents FROM finance_entries WHERE firm_id={firm.id} AND id={first}")
            .scalar::<i64>()
            .await?,
        Some(4_400)
    );
    let second = settle(firm.id, id, &admin, account, 6_000, 0, 0, "2027-02-02").await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("quitado")
    );
    assert!(
        query!("UPDATE finance_titles SET status='parcial' WHERE firm_id={firm.id} AND id={id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        finance::cancel_title(firm.id, id, "não deve cancelar", admin.id)
            .await
            .is_err()
    );
    assert!(finance::cancel_title(firm.id, id, "  ", admin.id).await.is_err());
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={second}")
            .scalar::<i64>()
            .await?
            .unwrap();
    finance::undo_title_settlement(
        firm.id,
        settlement_id,
        member(firm.id, admin.id).await?,
        admin.id,
        "2027-02-03",
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("parcial")
    );
    let first_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={first}")
            .scalar::<i64>()
            .await?
            .unwrap();
    finance::undo_title_settlement(
        firm.id,
        first_settlement,
        member(firm.id, admin.id).await?,
        admin.id,
        "2027-02-04",
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    finance::cancel_title(firm.id, id, "Contrato encerrado", admin.id).await?;
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.title.cancelled' AND subject_id={id}")
            .scalar::<serde_json::Value>().await?,
        Some(json!({"kind":"receber"}))
    );
    assert_eq!(
        query!("SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
            .scalar::<Encrypted<String>>()
            .await?
            .map(|value| value.as_str().to_owned())
            .as_deref(),
        Some("Contrato encerrado")
    );
    assert!(
        query!("DELETE FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
            .delete()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE finance_titles SET amount_cents=1 WHERE firm_id={firm.id} AND id={id}")
            .update()
            .await
            .is_err()
    );
    let payable_category = category(firm.id, "aluguel").await?;
    assert!(
        query!("UPDATE finance_titles SET kind='pagar' WHERE firm_id={firm.id} AND id={id}")
            .update()
            .await
            .is_err()
    );
    let other_firm = create!(Firm::factory(){name:"Firma immutable"}).await?;
    assert!(
        query!("UPDATE finance_titles SET firm_id={other_firm.id} WHERE firm_id={firm.id} AND id={id}")
            .update()
            .await
            .is_err()
    );
    let no_settlement = title(
        firm.id,
        &admin,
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
        query!("DELETE FROM finance_titles WHERE firm_id={firm.id} AND id={no_settlement}")
            .delete()
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn over_settlement_is_rejected_even_when_requests_race(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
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
async fn concurrent_firm_title_settlements_do_not_upgrade_shared_firm_locks(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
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
async fn database_triggers_reject_non_open_titles_truncate_and_direct_over_settlement(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let category_id = category(firm.id, "aluguel").await?;
    let member_id = member(firm.id, admin.id).await?;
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
    let id = title(
        firm.id,
        &admin,
        "pagar",
        category_id,
        10_000,
        "2027-02-15",
        1,
        None,
        None,
    )
    .await?[0];
    settle(firm.id, id, &admin, account, 6_000, 0, 0, "2027-02-01").await?;
    let extra_entry = ledger_entry(
        firm.id,
        &admin,
        account,
        category_id,
        5_000,
        "saida",
        "2027-02-02",
        "2027-01-01",
    )
    .await?;
    assert!(query!("INSERT INTO finance_title_settlements (firm_id,title_id,entry_id,principal_cents,acrescimo_cents,desconto_cents,paid_on) VALUES ({firm.id},{id},{extra_entry},5000,0,0,'2027-02-02')")
        .insert().await.is_err());
    Ok(())
}

#[laravel::test]
async fn settlement_reversal_link_must_match_exact_entry_and_cannot_be_prepopulated(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account = account(firm.id, &admin, "Reversal link checks").await?;
    let category_id = category(firm.id, "aluguel").await?;
    let title_id = title(
        firm.id,
        &admin,
        "pagar",
        category_id,
        10_000,
        "2027-03-01",
        1,
        None,
        None,
    )
    .await?[0];
    let settlement_entry = settle(firm.id, title_id, &admin, account, 1_000, 0, 0, "2027-02-01").await?;
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={settlement_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();

    let plain_entry = ledger_entry(
        firm.id,
        &admin,
        account,
        category_id,
        300,
        "saida",
        "2027-02-02",
        "2027-01-01",
    )
    .await?;
    assert!(query!("UPDATE finance_title_settlements SET reversed_by_entry_id={plain_entry} WHERE firm_id={firm.id} AND id={settlement_id}")
        .update().await.is_err());

    let unrelated_original = ledger_entry(
        firm.id,
        &admin,
        account,
        category_id,
        400,
        "saida",
        "2027-02-03",
        "2027-01-01",
    )
    .await?;
    let wrong_reversal = finance::reverse_entry(
        firm.id,
        unrelated_original,
        "Correção sem vínculo a título",
        member(firm.id, admin.id).await?,
        admin.id,
        "2027-02-04",
    )
    .await?;
    assert!(query!("UPDATE finance_title_settlements SET reversed_by_entry_id={wrong_reversal} WHERE firm_id={firm.id} AND id={settlement_id}")
        .update().await.is_err());

    let unused_entry = ledger_entry(
        firm.id,
        &admin,
        account,
        category_id,
        1_000,
        "saida",
        "2027-02-05",
        "2027-01-01",
    )
    .await?;
    assert!(query!("INSERT INTO finance_title_settlements (firm_id,title_id,entry_id,principal_cents,acrescimo_cents,desconto_cents,paid_on,reversed_by_entry_id) VALUES ({firm.id},{title_id},{unused_entry},1000,0,0,'2027-02-05',{wrong_reversal})")
        .insert().await.is_err());
    Ok(())
}

#[laravel::test]
async fn category_and_account_rules_and_overdue_use_sao_paulo_date(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account = account(firm.id, &admin, "Inativa").await?;
    let id = title(
        firm.id,
        &admin,
        "receber",
        category(firm.id, "honorarios_contratuais").await?,
        5_000,
        "2027-03-01",
        1,
        None,
        None,
    )
    .await?[0];
    assert!(
        title(
            firm.id,
            &admin,
            "receber",
            category(firm.id, "aluguel").await?,
            5_000,
            "2027-03-01",
            1,
            None,
            None
        )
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
    assert!(
        !finance::titles(firm.id, "receber")
            .await?
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .overdue
    );
    app.travel_to("2027-03-02T03:00:00Z".parse::<Timestamp>()?);
    assert!(
        finance::titles(firm.id, "receber")
            .await?
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .overdue
    );
    Ok(())
}

#[laravel::test]
async fn titles_reject_zero_value_installments_and_incompatible_finance_categories(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let payable_category = category(firm.id, "aluguel").await?;
    assert!(
        title(
            firm.id,
            &admin,
            "pagar",
            payable_category,
            1,
            "2027-03-01",
            2,
            None,
            None
        )
        .await
        .is_err()
    );
    let single = title(
        firm.id,
        &admin,
        "pagar",
        payable_category,
        1,
        "2027-03-01",
        1,
        None,
        None,
    )
    .await?;
    assert_eq!(single.len(), 1);
    assert!(
        title(
            firm.id,
            &admin,
            "pagar",
            payable_category,
            100,
            "2027-03-01",
            61,
            None,
            None
        )
        .await
        .is_err()
    );

    for (kind, code) in [
        ("pagar", "transferencia_contas"),
        ("receber", "transferencia_contas"),
        ("pagar", "valores_terceiros"),
        ("receber", "valores_terceiros"),
    ] {
        assert!(
            title(
                firm.id,
                &admin,
                kind,
                category(firm.id, code).await?,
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

#[laravel::test]
async fn settlement_rejects_nonpositive_net_amount(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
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

#[laravel::test]
async fn undo_audits_exact_metadata_and_copies_both_title_links(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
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
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let reversal_id = finance::undo_title_settlement(
        firm.id,
        settlement_id,
        member(firm.id, admin.id).await?,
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
    let reversal_link = query!(
        "SELECT contact_id,legal_case_id FROM finance_entry_links WHERE firm_id={firm.id} AND entry_id={reversal_id}"
    )
    .select_one_as::<(Option<i64>, Option<i64>)>()
    .await?
    .unwrap();
    assert_eq!(reversal_link, (Some(contact.id), Some(legal_case.id)));
    let audit = query!("SELECT action,metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.title.settlement_reversed' AND subject_id={title_id}")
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
async fn title_links_move_on_merge_and_disappear_on_erasure(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let source = create!(Contact::factory(){firm_id:firm.id,name:"Contato de origem"}).await?;
    let target = create!(Contact::factory(){firm_id:firm.id,name:"Contato de destino"}).await?;
    let linked = title(
        firm.id,
        &admin,
        "receber",
        category(firm.id, "honorarios_contratuais").await?,
        5000,
        "2027-03-01",
        1,
        Some(source.id),
        None,
    )
    .await?[0];
    contact_merge::merge(&admin, firm.id, source.id, target.id).await?;
    assert_eq!(
        query!("SELECT contact_id FROM finance_title_links WHERE firm_id={firm.id} AND title_id={linked}")
            .scalar::<i64>()
            .await?,
        Some(target.id)
    );
    let erase = create!(Contact::factory(){firm_id:firm.id,name:"Lead para eliminação"}).await?;
    let retained_case = create!(LegalCase::factory(){firm_id:firm.id,title:"Processo mantido"}).await?;
    let erased = title(
        firm.id,
        &admin,
        "receber",
        category(firm.id, "honorarios_contratuais").await?,
        5000,
        "2027-03-01",
        1,
        Some(erase.id),
        Some(retained_case.id),
    )
    .await?[0];
    assert!(!crm_retention::request_erasure(firm.id, erase.id, admin.id).await?);
    finance::cancel_title(firm.id, erased, "Contrato encerrado", admin.id).await?;
    assert!(crm_retention::request_erasure(firm.id, erase.id, admin.id).await?);
    assert_eq!(
        query!(
            "SELECT contact_id,legal_case_id FROM finance_title_links WHERE firm_id={firm.id} AND title_id={erased}"
        )
        .select_one_as::<(Option<i64>, Option<i64>)>()
        .await?,
        Some((None, Some(retained_case.id)))
    );
    Ok(())
}

#[laravel::test]
async fn finance_pages_mask_hidden_case_and_enforce_tenant_ids_and_permissions(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, supervised) = setup(&app).await?;
    grant_finance(firm.id, supervised.id).await?;
    let other = create!(Firm::factory(){name:"Outra firma"}).await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: other.id,
        user_id: admin.id,
        profile_id: admin_profile.id,
        active: true
    })
    .await?;
    let other_account = account(other.id, &admin, "Conta estrangeira").await?;
    let other_category = category(other.id, "aluguel").await?;
    let other_revenue_category = category(other.id, "honorarios_contratuais").await?;
    let other_contact = create!(Contact::factory(){firm_id:other.id,name:"Contato estrangeiro"}).await?;
    let other_case = create!(LegalCase::factory(){firm_id:other.id,title:"Processo estrangeiro"}).await?;
    let local_account = account(firm.id, &admin, "Conta local").await?;
    let local_category = category(firm.id, "honorarios_contratuais").await?;
    let hidden_contact = create!(Contact::factory(){firm_id:firm.id,name:"Cliente confidencial"}).await?;
    let mut case=create!(LegalCase::factory(){firm_id:firm.id,contact_id:Some(hidden_contact.id),title:"Caso confidencial",case_number:"4000001-11.2027.8.26.0100"}).await?;
    case.seal(admin.id).await?;
    let hidden_id = title(
        firm.id,
        &admin,
        "receber",
        local_category,
        1_000,
        "2027-03-01",
        1,
        Some(hidden_contact.id),
        Some(case.id),
    )
    .await?[0];
    let settled_entry_id = settle(firm.id, hidden_id, &admin, local_account, 1_000, 0, 0, "2027-02-01").await?;
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={settled_entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    finance::undo_title_settlement(
        firm.id,
        settlement_id,
        member(firm.id, admin.id).await?,
        admin.id,
        "2027-02-02",
    )
    .await?;
    query!("DELETE FROM case_members WHERE firm_id={firm.id} AND legal_case_id={case.id} AND user_id={supervised.id}")
        .delete()
        .await?;
    let supervised_profile =
        query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={supervised.id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    query!("DELETE FROM profile_permission WHERE profile_id={supervised_profile} AND permission_id=(SELECT id FROM permissions WHERE key='law.cases.all.view')").delete().await?;
    let list = app.get(format!("{TITLES}?kind=receber")).acting_as(&supervised).await;
    list.assert_status(200);
    let list_view = list.assert_ok().assert_inertia();
    list_view
        .equals("titles.0.description", "Processo restrito")
        .equals("titles.0.case_reference", "Processo restrito")
        .equals("titles.0.contact_name", "Processo restrito");
    assert!(list_view.prop("titles.0.legal_case_id").is_none());
    assert!(
        list_view
            .prop("titles.0.document_number")
            .is_some_and(|value| value.is_null())
    );
    assert!(list.text().contains("Processo restrito"));
    assert!(!list.text().contains("DOC-47"));
    assert!(!list.text().contains("4000001-11.2027.8.26.0100"));
    assert!(!list.text().contains("Cliente confidencial"));
    let ledger = app.get("/erp/financeiro").acting_as(&supervised).await;
    ledger
        .assert_ok()
        .assert_inertia()
        .equals("entries.0.reversal_reason", "Processo restrito");
    assert!(!ledger.text().contains("Estorno de baixa"));
    assert!(!ledger.text().contains("Cliente confidencial"));
    app.get("/erp/financeiro/titulos.csv?kind=receber")
        .acting_as(&supervised)
        .await
        .assert_status(403);
    let sup_profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={supervised.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let export_perm = query!("SELECT id FROM permissions WHERE key='exportar.dados'")
        .scalar::<i64>()
        .await?
        .unwrap();
    query!("INSERT INTO profile_permission (profile_id, permission_id) VALUES ({sup_profile}, {export_perm}) ON CONFLICT DO NOTHING")
        .statement()
        .await?;
    let csv = app
        .get("/erp/financeiro/titulos.csv?kind=receber")
        .acting_as(&supervised)
        .await;
    assert!(csv.text().contains("Processo restrito"));
    assert!(!csv.text().contains("DOC-47"));
    assert!(!csv.text().contains("4000001-11.2027.8.26.0100"));
    assert!(!csv.text().contains("Cliente confidencial"));
    let filtered_list = app
        .get(format!("{TITLES}?kind=receber&contact_id={}", hidden_contact.id))
        .acting_as(&supervised)
        .await;
    filtered_list.assert_ok().assert_inertia();
    assert!(filtered_list.assert_inertia().prop("titles.0.id").is_none());
    let filtered_csv = app
        .get(format!(
            "/erp/financeiro/titulos.csv?kind=receber&contact_id={}",
            hidden_contact.id
        ))
        .acting_as(&supervised)
        .await;
    assert!(
        filtered_csv
            .assert_ok()
            .text()
            .lines()
            .all(|line| !line.starts_with(&format!("{hidden_id},")))
    );
    for (key, value) in [
        ("category_id", other_category),
        ("default_account_id", other_account),
        ("contact_id", other_contact.id),
        ("legal_case_id", other_case.id),
    ] {
        let mut payload = json!({"kind":"receber","category_id":local_category,"default_account_id":local_account,"description":"teste","issued_on":"2027-01-01","due_on":"2027-03-01","competence_month":"2027-01-01","amount_brl":"1,00","installments":1});
        payload[key] = json!(value);
        app.post(TITLES)
            .acting_as(&admin)
            .json(payload)
            .await
            .assert_status(404);
    }
    app.post(TITLES)
        .acting_as(&admin)
        .json(json!({"kind":"invalido","category_id":other_category}))
        .await
        .assert_status(404);
    app.get(format!("{TITLES}?kind=invalido&category_id={other_category}"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.get(format!("{TITLES}.csv?kind=invalido&category_id={other_category}"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    let local_title = title(
        firm.id,
        &admin,
        "receber",
        local_category,
        2_000,
        "2027-04-01",
        1,
        None,
        None,
    )
    .await?[0];
    app.post(format!("{TITLES}/{local_title}/baixas"))
        .acting_as(&admin)
        .json(json!({"account_id":other_account,"principal_brl":"1,00","acrescimo_brl":"0,00","desconto_brl":"0,00","paid_on":"2027-03-01"}))
        .await
        .assert_status(404);
    app.post(TITLES).acting_as(&supervised).json(json!({"kind":"receber","category_id":local_category,"description":"não pode","issued_on":"bad","due_on":"bad","competence_month":"bad","amount_brl":"bad","installments":1,"legal_case_id":case.id})).await.assert_status(404);
    let hidden_entry = settle(firm.id, hidden_id, &admin, local_account, 500, 0, 0, "2027-03-02").await?;
    let hidden_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={hidden_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let ledger = app
        .get("/erp/financeiro")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert!(ledger.prop("entries").unwrap().as_array().unwrap().iter().any(|entry| {
        entry["id"] == json!(hidden_entry) && entry["active_title_settlement_id"] == json!(hidden_settlement)
    }));
    app.post(format!("{TITLES}/{hidden_id}/baixas"))
        .acting_as(&supervised)
        .json(json!({"account_id":local_account,"principal_brl":"1,00","acrescimo_brl":"0,00","desconto_brl":"0,00","paid_on":"2027-03-03"}))
        .await
        .assert_status(404);
    app.post(format!("{TITLES}/{hidden_id}/cancelamentos"))
        .acting_as(&supervised)
        .json(json!({"reason":"Cancelamento"}))
        .await
        .assert_status(404);
    app.post(format!("/erp/financeiro/baixas/{hidden_settlement}/estornos"))
        .acting_as(&supervised)
        .await
        .assert_status(404);
    let foreign_title = title(
        other.id,
        &admin,
        "receber",
        other_revenue_category,
        500,
        "2027-03-01",
        1,
        None,
        None,
    )
    .await?[0];
    app.post(format!("{TITLES}/{foreign_title}/baixas"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    let foreign_entry = settle(other.id, foreign_title, &admin, other_account, 500, 0, 0, "2027-03-02").await?;
    let foreign_settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={other.id} AND entry_id={foreign_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.post(format!("/erp/financeiro/baixas/{foreign_settlement}/estornos"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    let collaborator = user("colaborador").await?;
    let collaborator_profile =
        query!("SELECT profile_id FROM firm_user WHERE firm_id={firm.id} AND user_id={collaborator.id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    query!("DELETE FROM profile_permission WHERE profile_id={collaborator_profile} AND permission_id=(SELECT id FROM permissions WHERE key='finance.view')").delete().await?;
    app.get(TITLES).acting_as(&collaborator).await.assert_status(403);
    app.post(TITLES)
        .acting_as(&collaborator)
        .json(json!({}))
        .await
        .assert_status(403);
    let created=app.post(TITLES).acting_as(&admin).json(json!({"kind":"pagar","category_id":category(firm.id,"aluguel").await?,
        "description":"Criado pela rota","issued_on":"2027-01-01","due_on":"2027-05-01","competence_month":"2027-01-01","amount_brl":"12,34","installments":1})).await;
    created.assert_redirect();
    assert_eq!(
        query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id} AND id={hidden_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test]
async fn activity_metadata_csv_escape_and_encrypted_title_rotation(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let id = title(
        firm.id,
        &admin,
        "pagar",
        category(firm.id, "aluguel").await?,
        2_500,
        "2027-04-01",
        1,
        None,
        None,
    )
    .await?[0];
    let cipher = query!("SELECT description FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!cipher.contains("Título de teste"));
    assert!(cipher.starts_with("eyJpdiI6"));
    let audit =
        query!("SELECT action,metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.title.created'")
            .select_one_as::<(String, serde_json::Value)>()
            .await?
            .unwrap();
    assert_eq!(audit, ("finance.title.created".to_owned(), json!({"kind":"pagar"})));
    assert_eq!(app::http::handlers::erp::finance::csv_text_cell("=cmd"), "\"'=cmd\"");
    let formula_id = finance::create_titles(
        firm.id,
        finance::NewTitle {
            kind: "pagar",
            category_id: category(firm.id, "aluguel").await?,
            default_account_id: None,
            contact_id: None,
            legal_case_id: None,
            description: "=2+2",
            document_number: None,
            issued_on: "2027-01-01",
            due_on: "2027-04-02",
            competence_month: "2027-01-01",
            amount_cents: 100,
            installments: 1,
            created_by: member(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?[0];
    let _ = formula_id;
    let csv = app
        .get("/erp/financeiro/titulos.csv?kind=pagar")
        .acting_as(&admin)
        .await;
    assert!(csv.text().contains("\"'=2+2\""));
    Ok(())
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

#[laravel::test(app=app_with_previous_key)]
async fn title_descriptions_rotate_from_previous_app_key(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let id = title(
        firm.id,
        &admin,
        "pagar",
        category(firm.id, "aluguel").await?,
        2_500,
        "2027-04-01",
        1,
        None,
        None,
    )
    .await?[0];
    finance::cancel_title(firm.id, id, "Motivo de cancelamento antigo", admin.id).await?;
    let old_key = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?;
    let old = old_key.encrypt_string("Descrição da chave antiga")?;
    let old_reason = old_key.encrypt_string("Motivo de cancelamento antigo")?;
    laravel::db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.finance_title_description_rotation='on'")
            .statement()
            .await?;
        tx.query(
            "UPDATE finance_titles SET description=$1,cancellation_reason_encrypted=$2 WHERE firm_id=$3 AND id=$4",
        )
        .bind(old)
        .bind(old_reason)
        .bind(firm.id)
        .bind(id)
        .update()
        .await?;
        Ok(())
    })
    .await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let value = query!("SELECT description FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert!(!value.uses_previous_key());
    assert_eq!(value.as_str(), "Descrição da chave antiga");
    let reason = query!("SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id={firm.id} AND id={id}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert!(!reason.uses_previous_key());
    assert_eq!(reason.as_str(), "Motivo de cancelamento antigo");
    Ok(())
}
