use crate::common::finance::category_id;
use crate::common::members::membership_id;
use app::models::Firm;
use app::services::bank_reconciliation as reconciliation;
use app::services::finance;
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{account, entry, import, one_line_statement, setup};

#[laravel::test]
async fn direct_match_insert_rejects_a_database_mismatch(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta mismatch", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let entry_id = entry(
        firm.id,
        account_id,
        category_id(firm.id, "honorarios_contratuais").await?,
        100,
        "entrada",
        "2027-04-03",
        "Divergente",
        member,
        admin.id,
    )
    .await?;
    assert!(query!("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ({firm.id}, {account_id}, {line_id}, {entry_id}, {member})")
        .insert().await.is_err());
    let wrong_direction = entry(
        firm.id,
        account_id,
        category_id(firm.id, "aluguel").await?,
        123_456,
        "saida",
        "2027-04-04",
        "Direção divergente",
        member,
        admin.id,
    )
    .await?;
    assert!(query!("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ({firm.id}, {account_id}, {line_id}, {wrong_direction}, {member})")
        .insert().await.is_err());
    let other_account = account(firm.id, "Conta incompatível", 0).await?;
    let wrong_account_entry = entry(
        firm.id,
        other_account,
        category_id(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Conta divergente",
        member,
        admin.id,
    )
    .await?;
    assert!(query!("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ({firm.id}, {account_id}, {line_id}, {wrong_account_entry}, {member})")
        .insert().await.is_err());
    assert!(query!("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ({firm.id}, {other_account}, {line_id}, {entry_id}, {member})")
        .insert().await.is_err());
    let other_firm = Firm::factory().create().await?;
    let foreign_account = account(other_firm.id, "Conta firma alheia", 0).await?;
    let foreign_member = query!("INSERT INTO firm_user (firm_id, user_id, profile_id, active) SELECT {other_firm.id}, {admin.id}, id, true FROM profiles WHERE name = 'Administrator' RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let foreign_entry = entry(
        other_firm.id,
        foreign_account,
        category_id(other_firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Firma diferente",
        foreign_member,
        admin.id,
    )
    .await?;
    assert!(query!("INSERT INTO bank_reconciliation_matches (firm_id, account_id, line_id, entry_id, matched_by) VALUES ({other_firm.id}, {foreign_account}, {line_id}, {foreign_entry}, {foreign_member})")
        .insert().await.is_err());
    assert_eq!(
        query!("SELECT status FROM bank_statement_lines WHERE id = {line_id}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "pendente"
    );
    Ok(())
}

#[laravel::test]
async fn entry_creation_reuses_finance_rules_and_matches_atomically(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta de lançamento", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} AND amount_cents < 0 ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let entry_id = reconciliation::create_from_line(
        firm.id,
        line_id,
        category_id(firm.id, "aluguel").await?,
        member,
        admin.id,
    )
    .await?;
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'bank_reconciliation.created_entry' ORDER BY id DESC LIMIT 1").scalar::<serde_json::Value>().await?.unwrap(), json!({"kind":"entry_created", "entry_id":entry_id}));
    let created = reconciliation::reconciliation_entry(firm.id, entry_id).await?.unwrap();
    assert_eq!(created.account_id, account_id);
    assert_eq!(created.amount_cents, "2590");
    assert_eq!(created.direction, "saida");
    assert_eq!(created.occurred_on, "2027-04-04");
    assert_eq!(
        query!("SELECT status FROM bank_statement_lines WHERE id = {line_id}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "conciliado"
    );

    let restricted = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("personal-block", -300),
        member,
        admin.id,
    )
    .await?;
    let restricted_line = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {restricted.import_id} AND amount_cents < 0 ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    assert!(
        reconciliation::create_from_line(
            firm.id,
            restricted_line,
            category_id(firm.id, "despesa_pessoal").await?,
            member,
            admin.id
        )
        .await
        .is_err()
    );
    for code in [
        "valores_terceiros",
        "honorarios_sucumbencia",
        "sucumbencia_pendente_rateio",
        "sucumbencia_devida_advogado",
    ] {
        let error = reconciliation::create_from_line(
            firm.id,
            restricted_line,
            category_id(firm.id, code).await?,
            member,
            admin.id,
        )
        .await
        .unwrap_err();
        assert_eq!(error.status(), 422, "reserved category: {code}");
    }
    let custom_liability = query!("INSERT INTO finance_categories(firm_id,code,name,nature) VALUES ({firm.id},'custom_reconciliation_client_fund_liability','Passivo personalizado de terceiros','passivo_terceiros') RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let error = reconciliation::create_from_line(firm.id, restricted_line, custom_liability, member, admin.id)
        .await
        .unwrap_err();
    assert_eq!(error.status(), 422, "custom third-party liability category");
    assert_eq!(
        query!("SELECT status FROM bank_statement_lines WHERE id = {restricted_line}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "pendente"
    );
    Ok(())
}

#[laravel::test]
async fn ignore_unignore_unmatch_history_and_reversal_guard_work(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta de histórico", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    reconciliation::ignore_line(firm.id, line_id, "Duplicidade confirmada", true, admin.id).await?;
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'bank_reconciliation.ignored' ORDER BY id DESC LIMIT 1").scalar::<serde_json::Value>().await?.unwrap(), json!({"kind":"ignorado"}));
    assert_eq!(
        query!("SELECT status FROM bank_statement_lines WHERE id = {line_id}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "ignorado"
    );
    reconciliation::ignore_line(firm.id, line_id, "", false, admin.id).await?;
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'bank_reconciliation.unignored' ORDER BY id DESC LIMIT 1").scalar::<serde_json::Value>().await?.unwrap(), json!({"kind":"pendente"}));
    assert_eq!(
        query!("SELECT status FROM bank_statement_lines WHERE id = {line_id}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "pendente"
    );

    let posted = entry(
        firm.id,
        account_id,
        category_id(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-03",
        "Conciliado",
        member,
        admin.id,
    )
    .await?;
    reconciliation::confirm_match(firm.id, line_id, posted, member, admin.id).await?;
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'bank_reconciliation.matched' ORDER BY id DESC LIMIT 1").scalar::<serde_json::Value>().await?.unwrap(), json!({"kind":"match", "entry_id":posted}));
    assert!(
        finance::reverse_entry(firm.id, posted, "Corrigir", member, admin.id, "2027-04-05")
            .await
            .is_err()
    );
    let reversal_reason = laravel::crypt::encrypt_string("SQL direto")?;
    assert!(query!("INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month, description, created_by, reverses_entry_id, reversal_reason_encrypted) SELECT {firm.id}, account_id, category_id, amount_cents, 'saida', '2027-04-05', '2027-04-01', 'plain', {member}, id, {reversal_reason} FROM finance_entries WHERE firm_id = {firm.id} AND id = {posted}")
        .insert().await.is_err());
    reconciliation::unmatch(firm.id, line_id, member, admin.id).await?;
    let first_match_id =
        query!("SELECT id FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND line_id = {line_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'bank_reconciliation.unmatched' ORDER BY id DESC LIMIT 1").scalar::<serde_json::Value>().await?.unwrap(), json!({"kind":"unmatch", "entry_id":posted, "match_id":first_match_id}));
    assert_eq!(query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND line_id = {line_id} AND unmatched_at IS NOT NULL").scalar::<i64>().await?.unwrap(), 1);
    assert_eq!(
        query!("SELECT status FROM bank_statement_lines WHERE id = {line_id}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "pendente"
    );
    assert!(
        query!("DELETE FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND id = {first_match_id}")
            .delete()
            .await
            .is_err()
    );
    assert!(query!("UPDATE bank_reconciliation_matches SET matched_by = {member} WHERE firm_id = {firm.id} AND id = {first_match_id}").update().await.is_err());
    let rematch_entry = entry(
        firm.id,
        account_id,
        category_id(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Rematch",
        member,
        admin.id,
    )
    .await?;
    reconciliation::confirm_match(firm.id, line_id, rematch_entry, member, admin.id).await?;
    assert_eq!(
        query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND line_id = {line_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        2
    );
    assert_eq!(query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND line_id = {line_id} AND unmatched_at IS NULL").scalar::<i64>().await?.unwrap(), 1);
    reconciliation::unmatch(firm.id, line_id, member, admin.id).await?;
    assert!(
        finance::reverse_entry(firm.id, posted, "Após desfazer", member, admin.id, "2027-04-05")
            .await
            .is_ok()
    );
    Ok(())
}
