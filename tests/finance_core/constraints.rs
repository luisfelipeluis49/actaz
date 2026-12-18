use super::{account, category_id, direct_transfer_pair, direct_transfer_pair_with_group, member_id, new_entry, setup};
use app::services::finance;
use laravel::db::{self, query};
use laravel::testing::prelude::*;

const MIXED_GROUP_REVERSAL_LEG_SQL: &str =
    "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
    direction, occurred_on, competence_month, description, created_by,
    reverses_entry_id, reversal_reason_encrypted, transfer_group_id)
    VALUES ($1, $2, $3, 100, 'entrada', '2027-04-02', '2027-04-01', 'plain', $4,
        $5, $6, $7::uuid)";

const MIXED_GROUP_UNRELATED_LEG_SQL: &str =
    "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
    direction, occurred_on, competence_month, description, created_by, transfer_group_id)
    VALUES ($1, $2, $3, 100, 'saida', '2027-04-02', '2027-04-01', 'unrelated', $4, $5::uuid)";

/// Rules 20 and 22: direct SQL cannot create an ungrouped transfer or an invalid transfer pair.
#[laravel::test]
async fn rule_22_database_rejects_invalid_transfer_groups(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let from = account(firm.id, "Origem SQL", 0).await?;
    let to = account(firm.id, "Destino SQL", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let transfer_category = category_id(firm.id, "transferencia_contas").await?;
    assert_invalid_direct_transfers_rejected(firm.id, [from, to], transfer_category, member).await;

    let group_id = finance::transfer(
        firm.id,
        finance::NewTransfer {
            from_account: from,
            to_account: to,
            amount_cents: 100,
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Transferência íntegra",
            created_by: member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let original_leg = query!(
        "SELECT id FROM finance_entries WHERE firm_id = {firm.id}
        AND transfer_group_id::text = {group_id} AND account_id = {from}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let ids = [from, to, transfer_category, member];
    assert_mixed_group_reversal_rejected(firm.id, ids, original_leg).await?;
    assert_incomplete_group_reversal_rejected(firm.id, ids, original_leg).await?;
    Ok(())
}

async fn assert_invalid_direct_transfers_rejected(
    firm_id: i64,
    accounts: [i64; 2],
    transfer_category: i64,
    member: i64,
) {
    let [from, to] = accounts;
    assert!(
        query!(
            "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
        direction, occurred_on, competence_month, description, created_by)
        VALUES ({firm_id}, {from}, {transfer_category}, 100, 'saida', '2027-04-01', '2027-04-01', 'plain', {member})"
        )
        .insert()
        .await
        .is_err()
    );
    assert!(
        direct_transfer_pair(firm_id, [from, to], transfer_category, member, [100, 101], "entrada")
            .await
            .is_err()
    );
    assert!(
        direct_transfer_pair(firm_id, [from, to], transfer_category, member, [100, 100], "saida")
            .await
            .is_err()
    );
    assert!(
        direct_transfer_pair(firm_id, [from, from], transfer_category, member, [100, 100], "entrada")
            .await
            .is_err()
    );
}

async fn assert_mixed_group_reversal_rejected(firm_id: i64, ids: [i64; 4], original_leg: i64) -> laravel::Result<()> {
    let [from, to, transfer_category, member] = ids;
    let mixed_group = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(
        db::transaction(async |tx| {
            tx.query(MIXED_GROUP_REVERSAL_LEG_SQL)
                .bind(firm_id)
                .bind(from)
                .bind(transfer_category)
                .bind(member)
                .bind(original_leg)
                .bind(laravel::crypt::encrypt_string("Estorno parcial")?)
                .bind(&mixed_group)
                .insert()
                .await?;
            tx.query(MIXED_GROUP_UNRELATED_LEG_SQL)
                .bind(firm_id)
                .bind(to)
                .bind(transfer_category)
                .bind(member)
                .bind(&mixed_group)
                .insert()
                .await?;
            tx.query("SET CONSTRAINTS finance_transfer_group_check, finance_reversal_check IMMEDIATE")
                .statement()
                .await?;
            Ok(())
        })
        .await
        .is_err()
    );
    Ok(())
}

async fn assert_incomplete_group_reversal_rejected(
    firm_id: i64,
    ids: [i64; 4],
    original_leg: i64,
) -> laravel::Result<()> {
    let [from, _, transfer_category, member] = ids;
    assert!(
        db::transaction(async |tx| {
            tx.query(
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
            direction, occurred_on, competence_month, description, created_by,
            reverses_entry_id, reversal_reason_encrypted, transfer_group_id)
            VALUES ($1, $2, $3, 100, 'entrada', '2027-04-02', '2027-04-01', 'plain', $4,
                $5, $6, gen_random_uuid())",
            )
            .bind(firm_id)
            .bind(from)
            .bind(transfer_category)
            .bind(member)
            .bind(original_leg)
            .bind(laravel::crypt::encrypt_string("Estorno incompleto")?)
            .insert()
            .await?;
            tx.query("SET CONSTRAINTS finance_reversal_check IMMEDIATE")
                .statement()
                .await?;
            Ok(())
        })
        .await
        .is_err()
    );
    Ok(())
}

/// Rules 20 and 22: the unique transfer-leg constraint prevents concurrent reuse of a group UUID.
#[laravel::test]
async fn rule_22_concurrent_transfer_group_reuse_has_one_winner(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let from = account(firm.id, "Origem concorrente", 0).await?;
    let to = account(firm.id, "Destino concorrente", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let category = category_id(firm.id, "transferencia_contas").await?;
    let group = query!("SELECT gen_random_uuid()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    let first = Box::pin(direct_transfer_pair_with_group(
        firm.id,
        [from, to],
        category,
        member,
        [250, 250],
        "entrada",
        &group,
    ));
    let second = Box::pin(direct_transfer_pair_with_group(
        firm.id,
        [from, to],
        category,
        member,
        [250, 250],
        "entrada",
        &group,
    ));
    let (one, two) = tokio::join!(first, second);
    assert_eq!(usize::from(one.is_ok()) + usize::from(two.is_ok()), 1);
    Ok(())
}

/// Rules 20 and 22: reversals preserve category, account and cents, and long reasons are rejected by the database.
#[laravel::test]
async fn rule_22_database_rejects_mismatched_reversals(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let first = account(firm.id, "Conta original", 0).await?;
    let second = account(firm.id, "Conta diversa", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let original_category = category_id(firm.id, "honorarios_contratuais").await?;
    let other_category = category_id(firm.id, "software").await?;
    let original = new_entry(first, original_category, 5_000, "Original", member, admin.id);
    let original_id = finance::create_entry(firm.id, original).await?;
    for (account_id, category_id, amount) in [
        (first, original_category, 4_999),
        (first, other_category, 5_000),
        (second, original_category, 5_000),
    ] {
        let reason = laravel::crypt::encrypt_string("Correção")?;
        assert!(
            query!(
                "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents,
            direction, occurred_on, competence_month, description, created_by, reverses_entry_id, reversal_reason_encrypted)
            VALUES ({firm.id}, {account_id}, {category_id}, {amount}, 'saida', '2027-04-02', '2027-04-01',
                'plain', {member}, {original_id}, {reason})"
            )
            .insert()
            .await
            .is_err()
        );
    }
    assert!(
        finance::reverse_entry(firm.id, original_id, &"x".repeat(161), member, admin.id, "2027-04-02")
            .await
            .is_err()
    );
    Ok(())
}

/// Rule 22: simultaneous reversals serialize on the original entry and exactly one may commit.
#[laravel::test]
async fn rule_22_simultaneous_reversals_have_one_winner(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let account_id = account(firm.id, "Conta concorrente", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let category = category_id(firm.id, "honorarios_contratuais").await?;
    let entry = new_entry(account_id, category, 3_300, "Estorno concorrente", member, admin.id);
    let original = finance::create_entry(firm.id, entry).await?;
    let first = Box::pin(finance::reverse_entry(
        firm.id,
        original,
        "Primeira correção",
        member,
        admin.id,
        "2027-04-02",
    ));
    let second = Box::pin(finance::reverse_entry(
        firm.id,
        original,
        "Segunda correção",
        member,
        admin.id,
        "2027-04-02",
    ));
    let (one, two) = tokio::join!(first, second);
    assert_eq!(usize::from(one.is_ok()) + usize::from(two.is_ok()), 1);
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id = {firm.id} AND reverses_entry_id = {original}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        1
    );
    Ok(())
}

/// Rules 8 and 20: concurrent category nature changes and entries cannot both commit across the lock boundary.
#[laravel::test]
async fn rule_8_category_change_and_entry_race_is_serialized(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _) = setup().await?;
    let account_id = account(firm.id, "Conta concorrência", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let category_id =
        finance::create_category(firm.id, "race_category", "Categoria corrida", "despesa", admin.id).await?;
    let insert = Box::pin(finance::create_entry(
        firm.id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents: 100,
            direction: "saida",
            occurred_on: "2027-04-01",
            competence_month: "2027-04-01",
            description: "Corrida concorrente",
            contact_id: None,
            legal_case_id: None,
            created_by: member,
            audit_user_id: admin.id,
        },
    ));
    let change = Box::pin(finance::update_category(
        firm.id,
        category_id,
        "Despesa pessoal",
        true,
        "despesa_pessoal",
        admin.id,
    ));
    let (inserted, changed) = tokio::join!(insert, change);
    assert!(!inserted.is_ok() || !changed.is_ok());
    Ok(())
}
