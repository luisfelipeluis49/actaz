//! Where the clients of the firm pay (#519): one bank account, chosen by an administrator.
use super::{PATH, accounts::app_with_previous_key, setup};
use crate::common::finance::OLD_KEY;
use app::models::User;
use app::services::finance;
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

async fn account(firm_id: i64, admin: &User, kind: &str) -> laravel::Result<i64> {
    let account = finance::NewAccount {
        kind,
        name: "Conta de teste",
        bank_code: Some("001"),
        branch: Some("1234-5"),
        account_number: Some("998877"),
        opening_balance_cents: 0,
        opened_on: "2027-01-01",
        audit_user_id: admin.id,
    };
    finance::create_account(firm_id, account).await
}

fn details(pix_key: &str) -> Value {
    json!({"bank_code":"001","branch":"1234-5","account_number":"","pix_key":pix_key,"shown_on_invoices":true})
}

async fn shown(firm_id: i64) -> laravel::Result<Vec<i64>> {
    let rows = query!("SELECT id FROM finance_accounts WHERE firm_id={firm_id} AND shown_on_invoices")
        .select_as::<(i64,)>()
        .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

#[laravel::test]
async fn invoices_show_the_one_account_that_an_administrator_chose(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let first = account(firm.id, &admin, "banco").await?;
    let second = account(firm.id, &admin, "banco").await?;
    assert!(finance::receiving_account(firm.id).await?.is_none(), "nobody chose one");
    let put = async |id: i64, data: Value| {
        app.put(format!("{PATH}/contas/{id}/recebimento"))
            .acting_as(&admin)
            .json(data)
            .await
    };
    put(first, details("529.982.247-25")).await.assert_redirect();
    put(second, details("")).await.assert_redirect();
    assert_eq!(
        shown(firm.id).await?,
        [second],
        "the second takes the place of the first"
    );
    let chosen = finance::receiving_account(firm.id).await?.expect("account");
    assert_eq!(
        chosen.account_number.as_deref(),
        Some("998877"),
        "an empty field keeps the number"
    );
    assert_eq!(chosen.pix_key, None);

    put(second, details("11912345678")).await.assert_invalid(&["pix_key"]);
    let mut nothing = details("");
    nothing["branch"] = json!("");
    put(second, nothing).await.assert_invalid(&["shown_on_invoices"]);

    finance::deactivate_account(firm.id, second, admin.id).await?;
    assert!(
        shown(firm.id).await?.is_empty(),
        "clients do not pay into a closed account"
    );
    put(second, details("")).await.assert_invalid(&["shown_on_invoices"]);
    Ok(())
}

/// Rule 8: the money of clients stays apart, so its account is never the one of the invoices.
#[laravel::test]
async fn an_account_with_the_money_of_others_is_never_shown(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    for kind in ["transitoria_terceiros", "caixa"] {
        let id = account(firm.id, &admin, kind).await?;
        app.put(format!("{PATH}/contas/{id}/recebimento"))
            .acting_as(&admin)
            .json(details("529.982.247-25"))
            .await
            .assert_invalid(&["shown_on_invoices"]);
        let forced = query!("UPDATE finance_accounts SET shown_on_invoices=true WHERE id={id}")
            .update()
            .await;
        assert!(forced.is_err(), "the database refuses it too");
    }
    Ok(())
}

#[laravel::test]
async fn only_an_administrator_changes_or_reads_the_key(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let id = account(firm.id, &admin, "banco").await?;
    let path = format!("{PATH}/contas/{id}/recebimento");
    let key = "financeiro@exemplo.adv.br";
    app.put(&path)
        .acting_as(&admin)
        .json(details(key))
        .await
        .assert_redirect();
    let page = app.get(PATH).acting_as(&admin).await;
    assert!(page.text().contains(key) && !page.text().contains("998877"));

    let manager = crate::common::members::member_with_permissions(&firm, &["finance.view", "finance.manage"]).await?;
    app.put(&path)
        .acting_as(&manager)
        .json(details("529.982.247-25"))
        .await
        .assert_status(403);
    assert!(!app.get(PATH).acting_as(&manager).await.text().contains(key));

    let elsewhere = laravel::model::create!(app::models::Firm::factory() {}).await?;
    let foreign = account(elsewhere.id, &admin, "banco").await?;
    app.put(format!("{PATH}/contas/{foreign}/recebimento"))
        .acting_as(&admin)
        .json(details(key))
        .await
        .assert_status(404);
    let logged = query!(
        "SELECT metadata::text FROM activity_log WHERE firm_id={firm.id} AND action='finance.account.receiving_changed'"
    )
    .scalar::<String>()
    .await?
    .expect("audited");
    assert!(!logged.contains(key), "{logged}");
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn the_key_is_encrypted_and_rotated(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let id = account(firm.id, &admin, "banco").await?;
    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("52998224725")?;
    query!("UPDATE finance_accounts SET pix_key_encrypted={old} WHERE id={id}")
        .update()
        .await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let rotated = query!("SELECT pix_key_encrypted FROM finance_accounts WHERE id={id}")
        .scalar::<Encrypted<String>>()
        .await?
        .expect("key");
    assert!(!rotated.uses_previous_key());
    assert_eq!(rotated.as_str(), "52998224725");
    Ok(())
}
