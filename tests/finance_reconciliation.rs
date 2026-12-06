use app::models::{Firm, LegalCase, ProfilePermission, User};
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

#[test]
fn parser_enforces_ofx_structure_and_strict_dates_and_decodes_entities() {
    let source = std::str::from_utf8(include_bytes!("fixtures/ofx/statement-1x.ofx")).unwrap();
    let malformed = [
        source.replace("<DTPOSTED>20270403120000[-3:BRT]", "<DTPOSTED>20270403junk"),
        source.replace("</OFX>", ""),
        source.replace("</BANKTRANLIST>", ""),
        source.replace("<OFX>", "<OFX><STMTRS>"),
        source.replace("<TRNAMT>1234.56", "<TRNAMT>92233720368547758.08"),
        source.replace("<TRNAMT>1234.56", "<TRNAMT>1.234,56"),
        source.replace("<DTPOSTED>20270403120000[-3:BRT]", "<DTPOSTED>20270403120000[-3:]"),
        source
            .replace("<TRNAMT>1234.56", "<TRNAMT>+1234,56")
            .replace("<MEMO>Contrato de demonstracao", "<MEMO>A &amp; B &#x26; C"),
        source.replace("<OFX>", "<OFX><CURDEF>USD"),
        std::str::from_utf8(include_bytes!("fixtures/ofx/statement-2x.ofx"))
            .unwrap()
            .replace("</STMTRS>", ""),
        source
            .replace("<BANKTRANLIST>", "<IGNORED>")
            .replace("</BANKTRANLIST>", "</IGNORED>"),
    ];
    for invalid in malformed.iter().take(7) {
        assert!(
            reconciliation::parse_statement(invalid.as_bytes()).is_err(),
            "accepted: {invalid}"
        );
    }
    assert!(reconciliation::parse_statement(malformed[8].as_bytes()).is_err());
    assert!(reconciliation::parse_statement(malformed[9].as_bytes()).is_err());
    assert!(reconciliation::parse_statement(malformed[10].as_bytes()).is_err());
    let xml_without_close = std::str::from_utf8(include_bytes!("fixtures/ofx/statement-2x.ofx"))
        .unwrap()
        .replace("</OFX>", "");
    assert!(reconciliation::parse_statement(xml_without_close.as_bytes()).is_err());
    let valid = source.replace("<TRNAMT>1234.56", "<TRNAMT>+1234,56").replace(
        "<MEMO>Contrato de demonstracao",
        "<MEMO>A &amp; B &#x26; C &lt;D&gt; &quot;E&quot; &apos;F&apos;",
    );
    let parsed = reconciliation::parse_statement(valid.as_bytes()).unwrap();
    assert_eq!(parsed.lines[0].amount_cents, 123_456);
    assert_eq!(parsed.lines[0].memo, "A & B & C <D> \"E\" 'F'");
}

#[test]
fn parser_hashes_full_normalized_csv_description_and_accepts_exact_limits() {
    let prefix = "data;descricao;valor\n01/04/2027;";
    let suffix = ";1,00";
    let length = reconciliation::MAX_FILE_BYTES - prefix.len() - suffix.len();
    let exact = format!("{prefix}{}{suffix}", "x".repeat(length));
    assert_eq!(exact.len(), reconciliation::MAX_FILE_BYTES);
    assert!(reconciliation::parse_statement(exact.as_bytes()).is_ok());
    assert!(reconciliation::parse_statement(format!("{exact}x").as_bytes()).is_err());

    let mut rows = String::from("data;descricao;valor\n");
    for n in 0..reconciliation::MAX_STATEMENT_LINES {
        rows.push_str(&format!("01/04/2027;Linha {n};1,00\n"));
    }
    assert_eq!(
        reconciliation::parse_statement(rows.as_bytes()).unwrap().lines.len(),
        5_000
    );
    rows.push_str("01/04/2027;Linha extra;1,00\n");
    assert!(reconciliation::parse_statement(rows.as_bytes()).is_err());

    let long_a = format!("{}A", "x".repeat(255));
    let long_b = format!("{}B", "x".repeat(255));
    let csv = format!("data;descricao;valor\n01/04/2027;{long_a};1,00\n01/04/2027;{long_b};1,00");
    let parsed = reconciliation::parse_statement(csv.as_bytes()).unwrap();
    assert_ne!(parsed.lines[0].bank_txn_id, parsed.lines[1].bank_txn_id);
    assert_eq!(parsed.lines[0].memo.len(), 255);
}

#[test]
fn sgml_declared_windows_1252_is_decoded() {
    let mut bytes = include_bytes!("fixtures/ofx/statement-1x.ofx").to_vec();
    let start = bytes
        .windows(b"demonstracao".len())
        .position(|window| window == b"demonstracao")
        .unwrap();
    let end = start + b"demonstracao".len();
    bytes.splice(
        start..end,
        [b'd', b'e', b'm', b'o', b'n', b's', b't', b'r', b'a', 0xe7, 0xe3, b'o'],
    );
    let parsed = reconciliation::parse_statement(&bytes).unwrap();
    assert!(parsed.lines[0].memo.contains("demonstração"));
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
        closing_balance_date: None,
        currency: "BRL".to_owned(),
        bank_account_id: None,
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
    let malformed_late = "data;descricao;valor\n01/04/2027;Linha válida;1,00\n31/02/2027;Linha inválida;2,00";
    app.post(format!("{PATH}/importacoes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "statement",
            Attachment::from_data(malformed_late.as_bytes().to_vec(), "late.csv"),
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
async fn multipart_upload_accepts_ofx_sgml_xml_and_csv_and_deduplicates_fitid(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta multipart", 0).await?;
    let account_text = account_id.to_string();
    for (name, bytes) in [
        (
            "statement.ofx",
            include_bytes!("fixtures/ofx/statement-1x.ofx").as_slice(),
        ),
        (
            "statement.xml",
            include_bytes!("fixtures/ofx/statement-2x.ofx").as_slice(),
        ),
        ("statement.csv", include_bytes!("fixtures/ofx/statement.csv").as_slice()),
        (
            "statement-again.ofx",
            include_bytes!("fixtures/ofx/statement-1x.ofx").as_slice(),
        ),
    ] {
        app.post(format!("{PATH}/importacoes"))
            .acting_as(&admin)
            .header("accept", "application/json")
            .attach("statement", Attachment::from_data(bytes.to_vec(), name))
            .form([("account_id", account_text.as_str())])
            .await
            .assert_status(302);
    }
    let imported =
        query!("SELECT count(*) FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(imported, 6);
    let latest = query!("SELECT skipped FROM (SELECT i.id, (i.line_count - count(l.id))::bigint AS skipped FROM bank_statement_imports i LEFT JOIN bank_statement_lines l ON l.firm_id = i.firm_id AND l.import_id = i.id WHERE i.firm_id = {firm.id} AND i.account_id = {account_id} GROUP BY i.id ORDER BY i.id DESC LIMIT 1) t")
        .scalar::<i64>().await?.unwrap();
    assert_eq!(latest, 2, "re-imported FITIDs should be skipped");
    Ok(())
}

#[laravel::test]
async fn account_number_and_multiple_statement_checks_do_not_store_imports(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta com final", 0).await?;
    query!("UPDATE finance_accounts SET account_number_last4 = '1234' WHERE firm_id = {firm.id} AND id = {account_id}")
        .update()
        .await?;
    let source = std::str::from_utf8(include_bytes!("fixtures/ofx/statement-1x.ofx")).unwrap();
    let mismatch = source.replace(
        "<BANKMSGSRSV1>",
        "<BANKMSGSRSV1><BANKACCTFROM><ACCTID>00009999</ACCTID></BANKACCTFROM>",
    );
    let member = member_id(firm.id, admin.id).await?;
    let parsed = reconciliation::parse_statement(mismatch.as_bytes()).unwrap();
    assert!(
        reconciliation::import_statement(firm.id, account_id, parsed, member, admin.id)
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
    let matching = source.replace(
        "<BANKMSGSRSV1>",
        "<BANKMSGSRSV1><BANKACCTFROM><ACCTID>00001234</ACCTID></BANKACCTFROM>",
    );
    let parsed = reconciliation::parse_statement(matching.as_bytes()).unwrap();
    assert_eq!(
        reconciliation::import_statement(firm.id, account_id, parsed, member, admin.id)
            .await?
            .imported,
        2
    );

    let account_text = account_id.to_string();
    let multiple = source.replace("<OFX>", "<OFX><STMTRS><STMTRS>");
    let response = app
        .post(format!("{PATH}/importacoes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "statement",
            Attachment::from_data(multiple.into_bytes(), "multiple.ofx"),
        )
        .form([("account_id", account_text.as_str())])
        .await;
    response.assert_status(422);
    assert!(response.text().contains("mais de uma conta"));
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
async fn suggestions_exclude_wrong_amount_matched_and_reversal_entries(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta exclusões", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let first = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("exclusion-a", 123_456),
        member,
        admin.id,
    )
    .await?;
    let second = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("exclusion-b", 123_456),
        member,
        admin.id,
    )
    .await?;
    let first_line =
        query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {first.import_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let second_line =
        query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {second.import_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let good = entry(
        firm.id,
        account_id,
        category(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Already matched",
        member,
        admin.id,
    )
    .await?;
    let reversed = entry(
        firm.id,
        account_id,
        category(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Reversed original",
        member,
        admin.id,
    )
    .await?;
    finance::reverse_entry(firm.id, reversed, "Correção", member, admin.id, "2027-04-05").await?;
    entry(
        firm.id,
        account_id,
        category(firm.id, "honorarios_contratuais").await?,
        123_455,
        "entrada",
        "2027-04-04",
        "Wrong amount",
        member,
        admin.id,
    )
    .await?;
    reconciliation::confirm_match(firm.id, first_line, good, member, admin.id).await?;
    let pending =
        reconciliation::statement_lines_page(firm.id, account_id, "pendente", "2027-04", "2027-04", 1).await?;
    let second = pending.lines.iter().find(|line| line.id == second_line).unwrap();
    assert!(second.suggestions.is_empty());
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
    let wrong_direction = entry(
        firm.id,
        account_id,
        category(firm.id, "aluguel").await?,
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
        category(firm.id, "honorarios_contratuais").await?,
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
        category(other_firm.id, "honorarios_contratuais").await?,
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
            category(firm.id, "despesa_pessoal").await?,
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
            category(firm.id, code).await?,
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
async fn ignore_unignore_unmatch_history_and_reversal_guard_work(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta de histórico", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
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
        category(firm.id, "honorarios_contratuais").await?,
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
async fn concurrent_lines_cannot_match_the_same_entry(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta entry lock", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let first_import = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("same-entry-a", 123_456),
        member,
        admin.id,
    )
    .await?;
    let second_import = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("same-entry-b", 123_456),
        member,
        admin.id,
    )
    .await?;
    let first_line = query!(
        "SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {first_import.import_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let second_line = query!(
        "SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {second_import.import_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let entry_id = entry(
        firm.id,
        account_id,
        category(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Unique entry",
        member,
        admin.id,
    )
    .await?;
    let first = Box::pin(reconciliation::confirm_match(
        firm.id, first_line, entry_id, member, admin.id,
    ));
    let second = Box::pin(reconciliation::confirm_match(
        firm.id,
        second_line,
        entry_id,
        member,
        admin.id,
    ));
    let (first, second) = tokio::join!(first, second);
    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    assert_eq!(query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND entry_id = {entry_id} AND unmatched_at IS NULL").scalar::<i64>().await?.unwrap(), 1);
    Ok(())
}

#[laravel::test]
async fn concurrent_reversal_and_confirmation_have_one_winner(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta reversal race", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let imported = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("reversal-race", 123_456),
        member,
        admin.id,
    )
    .await?;
    let line_id =
        query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {imported.import_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let entry_id = entry(
        firm.id,
        account_id,
        category(firm.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-04",
        "Reversal race",
        member,
        admin.id,
    )
    .await?;
    let confirm = Box::pin(reconciliation::confirm_match(
        firm.id, line_id, entry_id, member, admin.id,
    ));
    let reverse = Box::pin(finance::reverse_entry(
        firm.id,
        entry_id,
        "Concorrência",
        member,
        admin.id,
        "2027-04-05",
    ));
    let (confirm, reverse) = tokio::join!(confirm, reverse);
    assert_eq!(usize::from(confirm.is_ok()) + usize::from(reverse.is_ok()), 1);
    let active = query!("SELECT count(*) FROM bank_reconciliation_matches WHERE firm_id = {firm.id} AND entry_id = {entry_id} AND unmatched_at IS NULL").scalar::<i64>().await?.unwrap();
    let reversed = query!(
        "SELECT EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = {firm.id} AND reverses_entry_id = {entry_id})"
    )
    .scalar::<bool>()
    .await?
    .unwrap();
    assert_ne!(active == 1, reversed, "entry must be matched or reversed, never both");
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
        closing_balance_date: Some("2027-04-04".to_owned()),
        currency: "BRL".to_owned(),
        bank_account_id: None,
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
    assert_eq!(summary.statement_balance_date.as_deref(), Some("2027-04-04"));
    assert_eq!(summary.statement_ledger_balance_cents.as_deref(), Some("12000"));
    assert_eq!(summary.difference_cents.as_deref(), Some("0"));
    assert_eq!(
        (summary.pending_count, summary.reconciled_count, summary.ignored_count),
        (1, 1, 1)
    );
    assert_eq!(summary.unmatched_entry_count, 1);
    let may = reconciliation::summary(firm.id, account_id, "2027-05", "2027-05").await?;
    assert_eq!(may.statement_balance_cents, None);
    assert_eq!(may.statement_ledger_balance_cents, None);
    assert_eq!(may.difference_cents, None);
    Ok(())
}

#[laravel::test]
async fn status_lists_filter_the_selected_period_and_paginate_without_truncating(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup(&app).await?;
    let account_id = account(firm.id, "Conta páginas", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let mut lines = (0..101)
        .map(|index| reconciliation::StatementLine {
            posted_on: "2027-04-04".to_owned(),
            amount_cents: 100 + index,
            bank_txn_id: format!("page-{index}"),
            memo: "linha".to_owned(),
        })
        .collect::<Vec<_>>();
    lines.push(reconciliation::StatementLine {
        posted_on: "2027-04-04".to_owned(),
        amount_cents: 500,
        bank_txn_id: "page-matched".to_owned(),
        memo: "conciliar".to_owned(),
    });
    lines.push(reconciliation::StatementLine {
        posted_on: "2027-04-04".to_owned(),
        amount_cents: -100,
        bank_txn_id: "page-ignored".to_owned(),
        memo: "ignorar".to_owned(),
    });
    lines.push(reconciliation::StatementLine {
        posted_on: "2027-05-04".to_owned(),
        amount_cents: -500,
        bank_txn_id: "may-ignored".to_owned(),
        memo: "maio".to_owned(),
    });
    reconciliation::import_statement(
        firm.id,
        account_id,
        reconciliation::ParsedStatement {
            file_kind: "csv",
            period_from: "2027-04-04".to_owned(),
            period_to: "2027-05-04".to_owned(),
            closing_balance_cents: None,
            closing_balance_date: None,
            currency: "BRL".to_owned(),
            bank_account_id: None,
            lines,
        },
        member,
        admin.id,
    )
    .await?;
    let april = query!("SELECT id, amount_cents FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id} AND posted_on = '2027-04-04' ORDER BY amount_cents")
        .select_as::<(i64, i64)>().await?;
    let category_id = category(firm.id, "honorarios_contratuais").await?;
    let matched_entry = entry(
        firm.id,
        account_id,
        category_id,
        500,
        "entrada",
        "2027-04-04",
        "Página matched",
        member,
        admin.id,
    )
    .await?;
    let matched_line = april.iter().find(|(_, amount)| *amount == 500).unwrap().0;
    reconciliation::confirm_match(firm.id, matched_line, matched_entry, member, admin.id).await?;
    reconciliation::ignore_line(
        firm.id,
        april.iter().find(|(_, amount)| *amount == -100).unwrap().0,
        "Teste de período",
        true,
        admin.id,
    )
    .await?;
    let may_line = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id} AND posted_on = '2027-05-04'").scalar::<i64>().await?.unwrap();
    reconciliation::ignore_line(firm.id, may_line, "Fora do período", true, admin.id).await?;
    let p1 = reconciliation::statement_lines_page(firm.id, account_id, "pendente", "2027-04", "2027-04", 1).await?;
    let p2 = reconciliation::statement_lines_page(firm.id, account_id, "pendente", "2027-04", "2027-04", 2).await?;
    assert_eq!((p1.lines.len(), p1.page, p1.last_page), (100, 1, 2));
    assert_eq!((p2.lines.len(), p2.page, p2.last_page), (1, 2, 2));
    assert_eq!(
        reconciliation::statement_lines_page(firm.id, account_id, "ignorado", "2027-04", "2027-04", 1)
            .await?
            .lines
            .len(),
        1
    );
    assert_eq!(
        reconciliation::statement_lines_page(firm.id, account_id, "conciliado", "2027-04", "2027-04", 1)
            .await?
            .lines
            .len(),
        1
    );
    assert_eq!(
        reconciliation::statement_lines_page(firm.id, account_id, "ignorado", "2027-04", "2027-04", 2)
            .await?
            .page,
        1
    );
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
    let other_account_text = other_account.to_string();
    app.post(format!("{PATH}/importacoes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "statement",
            Attachment::from_data(include_bytes!("fixtures/ofx/statement.csv").to_vec(), "valid.csv"),
        )
        .form([("account_id", other_account_text.as_str())])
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
        .equals("pending_lines.0.memo", "Compra fictícia")
        .equals("can_manage", false);
    assert!(view_page.assert_inertia().page().encrypt_history);
    app.post(format!("{PATH}/linhas/{local_line}/ignorar"))
        .acting_as(&viewer)
        .json(json!({"reason":"Não permitido"}))
        .await
        .assert_status(403);
    Ok(())
}

#[laravel::test]
async fn restricted_case_descriptions_are_redacted_in_suggestions_and_matches(app: Application) -> laravel::Result<()> {
    let (firm, admin, viewer) = setup(&app).await?;
    grant_permission(firm.id, viewer.id, "finance.view").await?;
    let account_id = account(firm.id, "Conta processo restrito", 0).await?;
    let member = member_id(firm.id, admin.id).await?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Segredo de família reservado",
        case_number: "1000123-35.2024.8.26.0100",
        description: "Texto privado inexistente fora deste teste",
    })
    .await?;
    sealed.seal(admin.id).await?;
    let first_import = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("sealed-pending", 12_345),
        member,
        admin.id,
    )
    .await?;
    let second_import = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("sealed-matched", 12_345),
        member,
        admin.id,
    )
    .await?;
    let pending_id = query!(
        "SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {first_import.import_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let matched_id = query!(
        "SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {second_import.import_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let category_id = category(firm.id, "honorarios_contratuais").await?;
    let legal_case_id = sealed.id;
    let firm_id = firm.id;
    let audit_user_id = admin.id;
    let make_case_entry = |date: &'static str| async move {
        finance::create_entry(
            firm_id,
            finance::NewEntry {
                account_id,
                category_id,
                amount_cents: 12_345,
                direction: "entrada",
                occurred_on: date,
                competence_month: "2027-04-01",
                description: "Lançamento com processo sigiloso",
                contact_id: None,
                legal_case_id: Some(legal_case_id),
                created_by: member,
                audit_user_id,
            },
        )
        .await
    };
    let suggested = make_case_entry("2027-04-04").await?;
    let matched = make_case_entry("2027-04-04").await?;
    reconciliation::confirm_match(firm.id, matched_id, matched, member, admin.id).await?;
    let response = app
        .get(format!("{PATH}?account_id={account_id}&from=2027-04&until=2027-04"))
        .acting_as(&viewer)
        .await;
    response.assert_ok();
    response
        .assert_inertia()
        .component("Erp/Finance/Reconciliation")
        .equals("pending_lines.0.suggestions.0.description", "Processo restrito")
        .equals("pending_lines.0.suggestions.0.case_reference", "Processo restrito")
        .equals("reconciled_lines.0.matched_entry_description", "Processo restrito")
        .equals("reconciled_lines.0.matched_entry_case_reference", "Processo restrito");
    assert!(pending_id < matched_id);
    assert_ne!(suggested, matched);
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
    assert!(!encrypted.uses_previous_key());
    let current_key = app.config().app.key.clone().unwrap();
    let database = laravel::db::manager();
    let current_only = app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("GEMINI_API_KEY", "")
        .with_env("GEMINI_PAID_SERVICES", "false")
        .with_services(move |services| {
            services.instance_as::<laravel::db::DatabaseManager>(database.into());
        })
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_KEY", current_key)
        .with_env("APP_PREVIOUS_KEYS", "")
        .create();
    current_only
        .scope(async || {
            assert!(laravel::config().app.previous_keys.is_empty());
            let after = query!("SELECT memo_encrypted FROM bank_statement_lines WHERE id = {line_id}")
                .scalar::<Encrypted<String>>()
                .await?
                .unwrap();
            assert_eq!(after.as_str(), "Anotação secreta do extrato");
            assert!(!after.uses_previous_key());
            Ok::<(), laravel::Error>(())
        })
        .await?;
    Ok(())
}
