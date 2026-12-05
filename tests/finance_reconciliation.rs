use app::models::{Firm, ProfilePermission, User};
use app::seeders;
use app::services::{bank_reconciliation as reconciliation, finance};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const PATH: &str = "/erp/financeiro/conciliacao";
const OLD_KEY: &str = "fin-prev-key-1234567890123456789";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

#[test]
fn parser_accepts_both_ofx_dialects_and_pt_br_csv() {
    let sgml = reconciliation::parse_statement(include_bytes!("fixtures/ofx/statement-1x.ofx")).unwrap();
    assert_eq!(sgml.file_kind, "ofx_sgml");
    assert_eq!(sgml.lines.len(), 2);
    assert_eq!(sgml.lines[0].amount_cents, 123_456);
    assert_eq!(sgml.lines[1].amount_cents, -2_590);
    assert_eq!(sgml.closing_balance_cents, Some(120_866));

    let xml = reconciliation::parse_statement(include_bytes!("fixtures/ofx/statement-2x.ofx")).unwrap();
    assert_eq!(xml.file_kind, "ofx_xml");
    assert_eq!(xml.lines[0].amount_cents, -9_901);
    assert_eq!(xml.closing_balance_cents, Some(50_099));

    let csv = reconciliation::parse_statement(include_bytes!("fixtures/ofx/statement.csv")).unwrap();
    assert_eq!(csv.file_kind, "csv");
    assert_eq!(csv.lines.len(), 3);
    assert_eq!(csv.lines[0].amount_cents, 123_456);
    assert_eq!(csv.lines[1].amount_cents, -2_590);
    assert_ne!(csv.lines[1].bank_txn_id, csv.lines[2].bank_txn_id);
    assert_eq!(csv.closing_balance_cents, None);
}

#[test]
fn parser_rejects_size_line_and_format_violations() {
    assert!(reconciliation::parse_statement(&vec![b'x'; reconciliation::MAX_FILE_BYTES + 1]).is_err());
    let mut too_many = String::from("data;descricao;valor\n");
    for day in 0..=reconciliation::MAX_STATEMENT_LINES {
        too_many.push_str(&format!("01/04/2027;Transação {day};1,00\n"));
    }
    assert!(reconciliation::parse_statement(too_many.as_bytes()).is_err());
    assert!(reconciliation::parse_statement(b"data;descricao;valor\n31/02/2027;Falha;1,00").is_err());
    assert!(reconciliation::parse_statement(b"data;descricao;valor\n01/04/2027;Zero;0,00").is_err());
    assert!(reconciliation::parse_statement(b"data;descricao;valor\n01/04/2027;Valor;1.23").is_err());
    assert!(
        reconciliation::parse_statement(b"<?xml version='1.0'?><OFX><STMTTRN><TRNAMT>5.00</TRNAMT></STMTTRN></OFX>")
            .is_err()
    );
}

async fn setup(app: &Application) -> laravel::Result<(Firm, User, User)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = seeded_user("admin").await?;
    let viewer = seeded_user("supervisionado").await?;
    Ok((firm, admin, viewer))
}

async fn seeded_user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn member_id(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn account(firm_id: i64, name: &str, opening: i64) -> laravel::Result<i64> {
    let admin = seeded_user("admin").await?;
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name,
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: opening,
            opened_on: "2027-04-01",
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id = {firm_id} AND code = {code}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

#[allow(clippy::too_many_arguments)]
async fn entry(
    firm_id: i64,
    account_id: i64,
    category_id: i64,
    amount_cents: i64,
    direction: &str,
    date: &str,
    description: &str,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    finance::create_entry(
        firm_id,
        finance::NewEntry {
            account_id,
            category_id,
            amount_cents,
            direction,
            occurred_on: date,
            competence_month: "2027-04-01",
            description,
            contact_id: None,
            legal_case_id: None,
            created_by,
            audit_user_id,
        },
    )
    .await
}

fn parsed_csv() -> reconciliation::ParsedStatement {
    reconciliation::parse_statement(include_bytes!("fixtures/ofx/statement.csv")).unwrap()
}

fn one_line_statement(id: &str, amount_cents: i64) -> reconciliation::ParsedStatement {
    reconciliation::ParsedStatement {
        file_kind: "csv",
        period_from: "2027-04-04".to_owned(),
        period_to: "2027-04-04".to_owned(),
        closing_balance_cents: None,
        lines: vec![reconciliation::StatementLine {
            posted_on: "2027-04-04".to_owned(),
            amount_cents,
            bank_txn_id: id.to_owned(),
            memo: "Linha fictícia de teste".to_owned(),
        }],
    }
}

async fn import(
    firm_id: i64,
    account_id: i64,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<reconciliation::ImportResult> {
    reconciliation::import_statement(firm_id, account_id, parsed_csv(), created_by, audit_user_id).await
}

async fn grant_permission(firm_id: i64, user_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id = query!("SELECT profile_id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let permission_id = query!("SELECT id FROM permissions WHERE key = {key}")
        .scalar::<i64>()
        .await?
        .unwrap();
    if !query!("SELECT EXISTS (SELECT 1 FROM profile_permission WHERE profile_id = {profile_id} AND permission_id = {permission_id})")
        .scalar::<bool>().await?.unwrap_or(false)
    {
        create!(ProfilePermission { profile_id, permission_id }).await?;
    }
    Ok(())
}

#[laravel::test]
async fn malformed_upload_returns_422_and_stores_nothing(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta CSV inválido", 0).await?;
    let account_text = account_id.to_string();
    app.post(format!("{PATH}/importacoes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "statement",
            Attachment::from_data("arquivo inválido".as_bytes().to_vec(), "invalid.csv"),
        )
        .form([("account_id", account_text.as_str())])
        .await
        .assert_status(422);
    assert_eq!(
        query!("SELECT count(*) FROM bank_statement_imports WHERE firm_id = {firm.id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    assert_eq!(
        query!("SELECT count(*) FROM bank_statement_lines WHERE firm_id = {firm.id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}

#[laravel::test]
async fn imports_skip_duplicates_and_keep_encrypted_memos(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta de importação", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let first = import(firm.id, account_id, member, admin.id).await?;
    let second = import(firm.id, account_id, member, admin.id).await?;
    assert_eq!((first.imported, first.skipped), (3, 0));
    assert_eq!((second.imported, second.skipped), (0, 3));
    assert_eq!(
        query!("SELECT count(*) FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        3
    );
    let stored = query!("SELECT memo_encrypted FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id} ORDER BY id LIMIT 1")
        .scalar::<String>().await?.unwrap();
    assert!(!stored.contains("Honorário de exemplo"));
    let details = query!("SELECT metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'bank_reconciliation.imported' ORDER BY id DESC LIMIT 1")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(
        details,
        json!({"kind":"csv", "line_count":3, "imported":0, "skipped":3})
    );
    Ok(())
}

#[laravel::test]
async fn inactive_account_is_rejected_before_import_storage(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta inativa", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    finance::deactivate_account(firm.id, account_id, admin.id).await?;
    assert!(
        reconciliation::import_statement(firm.id, account_id, parsed_csv(), member, admin.id)
            .await
            .is_err()
    );
    assert_eq!(
        query!("SELECT count(*) FROM bank_statement_imports WHERE firm_id = {firm.id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}

#[laravel::test]
async fn suggestions_require_same_account_direction_amount_and_three_days(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta de sugestões", 0).await?;
    let other_account = account(firm.id, "Outra conta", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} AND amount_cents = 123456")
        .scalar::<i64>().await?.unwrap();
    let fee = category(firm.id, "honorarios_contratuais").await?;
    let good = entry(
        firm.id,
        account_id,
        fee,
        123_456,
        "entrada",
        "2027-04-05",
        "Candidato",
        member,
        admin.id,
    )
    .await?;
    entry(
        firm.id,
        account_id,
        fee,
        123_456,
        "entrada",
        "2027-04-07",
        "Fora da janela",
        member,
        admin.id,
    )
    .await?;
    entry(
        firm.id,
        account_id,
        fee,
        123_456,
        "saida",
        "2027-04-03",
        "Direção diferente",
        member,
        admin.id,
    )
    .await?;
    entry(
        firm.id,
        other_account,
        fee,
        123_456,
        "entrada",
        "2027-04-03",
        "Conta diferente",
        member,
        admin.id,
    )
    .await?;
    let rows = reconciliation::statement_lines(firm.id, account_id, "pendente").await?;
    let selected = rows.iter().find(|line| line.id == line_id).unwrap();
    assert_eq!(selected.suggestions.len(), 1);
    assert_eq!(selected.suggestions[0].entry_id, good);
    assert_eq!(selected.suggestions[0].date_distance, 2);
    Ok(())
}

#[laravel::test]
async fn direct_match_insert_rejects_a_database_mismatch(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta mismatch", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let entry_id = entry(
        firm.id,
        account_id,
        category(firm.id, "honorarios_contratuais").await?,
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
async fn entry_creation_reuses_finance_rules_and_matches_atomically(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta de lançamento", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} AND amount_cents < 0 ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let entry_id =
        reconciliation::create_from_line(firm.id, line_id, category(firm.id, "aluguel").await?, member, admin.id)
            .await?;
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
            category(firm.id, "despesa_pessoal").await?,
            member,
            admin.id
        )
        .await
        .is_err()
    );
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
async fn ignore_unignore_unmatch_history_and_reversal_guard_work(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta de histórico", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    reconciliation::ignore_line(firm.id, line_id, "Duplicidade confirmada", true, admin.id).await?;
    assert_eq!(
        query!("SELECT status FROM bank_statement_lines WHERE id = {line_id}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "ignorado"
    );
    reconciliation::ignore_line(firm.id, line_id, "", false, admin.id).await?;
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
        category(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-03",
        "Conciliado",
        member,
        admin.id,
    )
    .await?;
    reconciliation::confirm_match(firm.id, line_id, posted, member, admin.id).await?;
    assert!(
        finance::reverse_entry(firm.id, posted, "Corrigir", member, admin.id, "2027-04-05")
            .await
            .is_err()
    );
    assert!(query!("INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month, description, created_by, reverses_entry_id, reversal_reason) SELECT {firm.id}, account_id, category_id, amount_cents, 'saida', '2027-04-05', '2027-04-01', 'plain', {member}, id, 'SQL direto' FROM finance_entries WHERE firm_id = {firm.id} AND id = {posted}")
        .insert().await.is_err());
    reconciliation::unmatch(firm.id, line_id, member, admin.id).await?;
    assert_eq!(query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND line_id = {line_id} AND unmatched_at IS NOT NULL").scalar::<i64>().await?.unwrap(), 1);
    assert_eq!(
        query!("SELECT status FROM bank_statement_lines WHERE id = {line_id}")
            .scalar::<String>()
            .await?
            .unwrap(),
        "pendente"
    );
    assert!(
        finance::reverse_entry(firm.id, posted, "Após desfazer", member, admin.id, "2027-04-05")
            .await
            .is_ok()
    );
    Ok(())
}

#[laravel::test]
async fn concurrent_double_confirm_has_exactly_one_winner(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta concorrente", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let imported = import(firm.id, account_id, member, admin.id).await?;
    let line_id = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let category_id = category(firm.id, "honorarios_contratuais").await?;
    let one = entry(
        firm.id,
        account_id,
        category_id,
        123_456,
        "entrada",
        "2027-04-03",
        "Concorrente 1",
        member,
        admin.id,
    )
    .await?;
    let two = entry(
        firm.id,
        account_id,
        category_id,
        123_456,
        "entrada",
        "2027-04-03",
        "Concorrente 2",
        member,
        admin.id,
    )
    .await?;
    let first = Box::pin(reconciliation::confirm_match(firm.id, line_id, one, member, admin.id));
    let second = Box::pin(reconciliation::confirm_match(firm.id, line_id, two, member, admin.id));
    let (first, second) = tokio::join!(first, second);
    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    assert_eq!(query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND line_id = {line_id} AND unmatched_at IS NULL").scalar::<i64>().await?.unwrap(), 1);
    Ok(())
}

#[laravel::test]
async fn summary_uses_period_end_balance_and_status_counts(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta resumo", 10_000).await?;
    let member = member_id(firm.id, admin.id).await?;
    let parsed = reconciliation::ParsedStatement {
        file_kind: "csv",
        period_from: "2027-04-03".to_owned(),
        period_to: "2027-04-05".to_owned(),
        closing_balance_cents: Some(12_000),
        lines: vec![
            reconciliation::StatementLine {
                posted_on: "2027-04-03".to_owned(),
                amount_cents: 2_000,
                bank_txn_id: "sum-1".to_owned(),
                memo: "entrada conciliada".to_owned(),
            },
            reconciliation::StatementLine {
                posted_on: "2027-04-04".to_owned(),
                amount_cents: 3_000,
                bank_txn_id: "sum-2".to_owned(),
                memo: "pendente".to_owned(),
            },
            reconciliation::StatementLine {
                posted_on: "2027-04-05".to_owned(),
                amount_cents: -2_000,
                bank_txn_id: "sum-3".to_owned(),
                memo: "ignorada".to_owned(),
            },
        ],
    };
    let imported = reconciliation::import_statement(firm.id, account_id, parsed, member, admin.id).await?;
    let lines = query!("SELECT id, amount_cents FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id} ORDER BY id")
        .select_as::<(i64, i64)>().await?;
    let fee = category(firm.id, "honorarios_contratuais").await?;
    let matched_entry = entry(
        firm.id,
        account_id,
        fee,
        2_000,
        "entrada",
        "2027-04-03",
        "Matched",
        member,
        admin.id,
    )
    .await?;
    entry(
        firm.id,
        account_id,
        fee,
        500,
        "entrada",
        "2027-04-05",
        "Unmatched",
        member,
        admin.id,
    )
    .await?;
    reconciliation::confirm_match(firm.id, lines[0].0, matched_entry, member, admin.id).await?;
    reconciliation::ignore_line(firm.id, lines[2].0, "Ignorada", true, admin.id).await?;
    let summary = reconciliation::summary(firm.id, account_id, "2027-04", "2027-04").await?;
    assert_eq!(summary.ledger_balance_cents, "12500");
    assert_eq!(summary.statement_balance_cents.as_deref(), Some("12000"));
    assert_eq!(summary.difference_cents.as_deref(), Some("-500"));
    assert_eq!(
        (summary.pending_count, summary.reconciled_count, summary.ignored_count),
        (1, 1, 1)
    );
    assert_eq!(summary.unmatched_entry_count, 1);
    Ok(())
}

#[laravel::test]
async fn unauthorized_user_and_cross_firm_ids_are_hidden(app: Application) -> laravel::Result<()> {
    let (firm, admin, viewer) = setup(&app).await?;
    let account_id = account(firm.id, "Conta protegida", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let local_import = import(firm.id, account_id, member, admin.id).await?;
    let local_line = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {local_import.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let other = Firm::factory().create().await?;
    let other_account = account(other.id, "Conta de outra firma", 0).await?;
    let other_member = query!("INSERT INTO firm_user (firm_id, user_id, profile_id, active) SELECT {other.id}, {admin.id}, id, true FROM profiles WHERE name = 'Administrator' RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let other_import =
        reconciliation::import_statement(other.id, other_account, parsed_csv(), other_member, admin.id).await?;
    let other_line = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {other.id} AND import_id = {other_import.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let other_entry = entry(
        other.id,
        other_account,
        category(other.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-03",
        "Externo",
        other_member,
        admin.id,
    )
    .await?;
    let other_category = category(other.id, "honorarios_contratuais").await?;

    app.get(format!("{PATH}?account_id={other_account}&from=2027-04&until=2027-04"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.get(format!("{PATH}/importacoes/{}", other_import.import_id))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.post(format!("{PATH}/linhas/{other_line}/conciliar"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/linhas/{local_line}/conciliar"))
        .acting_as(&admin)
        .json(json!({"entry_id":other_entry}))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/linhas/{local_line}/lancamento"))
        .acting_as(&admin)
        .json(json!({"category_id":other_category}))
        .await
        .assert_status(404);
    app.get(PATH).acting_as(&viewer).await.assert_status(403);
    grant_permission(firm.id, viewer.id, "finance.view").await?;
    let view_page = app
        .get(format!("{PATH}?account_id={account_id}&from=2027-04&until=2027-04"))
        .acting_as(&viewer)
        .await;
    view_page
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_inertia()
        .component("Erp/Finance/Reconciliation")
        .equals("pending_lines.0.memo", "Compra fictícia");
    assert!(view_page.assert_inertia().page().encrypt_history);
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn encrypted_memos_rotate_to_the_current_key(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta com histórico protegido", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Anotação secreta do extrato")?;
    let import_id = query!("INSERT INTO bank_statement_imports (firm_id, account_id, period_from, period_to, file_kind, line_count, created_by) VALUES ({firm.id}, {account_id}, '2027-04-03', '2027-04-03', 'csv', 1, {member}) RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let line_id = query!("INSERT INTO bank_statement_lines (firm_id, import_id, account_id, posted_on, amount_cents, bank_txn_id, memo_encrypted) VALUES ({firm.id}, {import_id}, {account_id}, '2027-04-03', 100, 'rotation-1', {old}) RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let raw = query!("SELECT memo_encrypted FROM bank_statement_lines WHERE id = {line_id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!raw.contains("Anotação secreta"));
    let (_, _, rotated) = finance::rotate_encrypted_fields().await?;
    assert_eq!(rotated, 1);
    let encrypted = query!("SELECT memo_encrypted FROM bank_statement_lines WHERE id = {line_id}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert_eq!(encrypted.as_str(), "Anotação secreta do extrato");
    Ok(())
}
