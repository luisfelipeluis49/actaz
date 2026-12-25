//! Who may mark a frequent opposing party, from which row, and what of hidden cases is never told (ADR 0025).

use app::models::{Firm, FirmUser, LegalCase, User};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

use super::frequent::{against, mark};
use super::matrix::{case_of, report};
use super::{client, path, seeded};
use crate::common::crm::user;

const BANK: &str = "Banco Aurora Austral";
const LIST: &str = "/erp/crm/partes-frequentes";
const CNPJ: &str = "11222333000181";

async fn confidential(firm_id: i64, party: &str) -> laravel::Result<LegalCase> {
    let case = case_of(firm_id, None, party).await?;
    db::query!("UPDATE legal_cases SET confidentiality_level = 'confidencial' WHERE id = {case.id}")
        .update()
        .await?;
    LegalCase::find_or_fail(case.id).await
}

async fn make_responsible(firm: &Firm, lawyer: &User, id: i64) -> laravel::Result<()> {
    let member = FirmUser::active_in_firm(lawyer.id, firm.id).await?.unwrap();
    db::query!("UPDATE opportunities SET responsible_member_id = {member.id} WHERE id = {id}")
        .update()
        .await?;
    Ok(())
}

async fn mark_from(app: &Application, actor: &User, id: i64, body: Value) -> TestResponse {
    app.post(path(id, "partes-frequentes"))
        .acting_as(actor)
        .json(body)
        .await
}

fn choice(name: &str) -> Value {
    json!({"name": name, "reason": "Ré em muitos processos"})
}

#[laravel::test]
async fn a_row_offers_the_mark_only_to_who_may_clear(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, collaborator) = seeded().await?;
    case_of(firm.id, None, &format!("{BANK} S.A.; Ana Dias Prates")).await?;
    let id = against(firm.id, "Kleber Queiroga Yamada", BANK).await?;

    assert_eq!(report(&app, &admin, id).await["hits"][0]["markable"], json!([BANK]));
    assert_eq!(report(&app, &lawyer, id).await["hits"][0]["markable"], json!([]));
    mark_from(&app, &lawyer, id, choice(BANK)).await.assert_forbidden();
    mark_from(&app, &collaborator, id, choice(BANK))
        .await
        .assert_forbidden();

    make_responsible(&firm, &lawyer, id).await?;
    mark_from(&app, &lawyer, id, choice("Ana Dias Prates"))
        .await
        .assert_status(409);
    mark_from(&app, &lawyer, id, choice(BANK))
        .await
        .assert_ok()
        .assert_json_path("report.hits", json!([]))
        .assert_json_path("report.frequent.0.cases", 1);
    Ok(())
}

/// The log has the id of the mark and never the name; the list shows it and undoes it.
#[laravel::test]
async fn marks_are_listed_logged_without_the_name_and_undone(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, collaborator) = seeded().await?;
    mark(firm.id, &admin, BANK).await?;
    let id = db::query!("SELECT id FROM frequent_opposing_parties WHERE firm_id = {firm.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let reason = db::query!("SELECT reason FROM frequent_opposing_parties WHERE id = {id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!reason.contains("processos"), "the reason is encrypted");

    app.get(LIST).acting_as(&collaborator).await.assert_forbidden();
    let listed = app.get(LIST).acting_as(&admin).await;
    listed
        .assert_inertia()
        .equals("parties.0.name", BANK)
        .equals("parties.0.reason", "Ré em muitos processos")
        .equals("parties.0.has_document", false);

    assert_foreign_mark_is_unknown(&app, &admin).await?;
    app.delete(format!("{LIST}/{id}"))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.delete(format!("{LIST}/{id}"))
        .acting_as(&admin)
        .await
        .assert_redirect();
    assert_logged_without_the_name(firm.id, id).await
}

async fn assert_foreign_mark_is_unknown(app: &Application, admin: &User) -> laravel::Result<()> {
    let foreign = create!(Firm::factory() {}).await?;
    mark(foreign.id, admin, "Banco Alheio Sul").await?;
    let other = db::query!("SELECT id FROM frequent_opposing_parties WHERE firm_id = {foreign.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.delete(format!("{LIST}/{other}"))
        .acting_as(admin)
        .await
        .assert_not_found();
    Ok(())
}

async fn assert_logged_without_the_name(firm_id: i64, id: i64) -> laravel::Result<()> {
    let logged = db::query!(
        "SELECT action, metadata::text FROM activity_log
         WHERE firm_id = {firm_id} AND subject_type = 'FrequentOpposingParty' AND subject_id = {id} ORDER BY id"
    )
    .select_as::<(String, String)>()
    .await?;
    assert_eq!(
        logged,
        [
            ("frequent_party.marked".to_owned(), "{}".to_owned()),
            ("frequent_party.unmarked".to_owned(), "{}".to_owned()),
        ]
    );
    Ok(())
}

/// A hidden case is not counted and nothing says that it is there.
#[laravel::test]
async fn hidden_cases_are_neither_counted_nor_hinted_at(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    mark(firm.id, &admin, BANK).await?;
    let id = against(firm.id, "Kleber Queiroga Yamada", BANK).await?;
    let without = report(&app, &lawyer, id).await;
    confidential(firm.id, BANK).await?;

    let with = report(&app, &lawyer, id).await;
    assert_eq!(with["hits"], json!([]));
    assert_eq!(with["frequent"], without["frequent"]);
    assert_eq!(with["frequent"], json!([{"name": BANK, "cases": 0}]));
    assert_eq!(report(&app, &admin, id).await["frequent"][0]["cases"], 1);
    Ok(())
}

/// The list is seen by the whole firm: a name that only a hidden case holds in clear cannot get into it.
#[laravel::test]
async fn a_name_known_only_from_a_hidden_case_cannot_be_marked(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let subject = confidential(firm.id, BANK).await?;
    let hidden = confidential(firm.id, BANK).await?;
    let address = format!("/erp/juridico/cases/{}", subject.id);
    let check = || {
        app.post(format!("{address}/verificacoes-de-conflito"))
            .acting_as(&admin)
            .json(json!({}))
    };
    let post = || {
        app.post(format!("{address}/partes-frequentes"))
            .acting_as(&admin)
            .json(choice(BANK))
    };
    check()
        .await
        .assert_json_path("report.hits.0.case_id", hidden.id)
        .assert_json_path("report.hits.0.markable", json!([]));
    post().await.assert_status(409);
    app.post(format!("{address}/partes-frequentes"))
        .acting_as(&lawyer)
        .json(choice(BANK))
        .await
        .assert_not_found();

    case_of(firm.id, None, BANK).await?;
    post()
        .await
        .assert_ok()
        .assert_json_path("status", "clear")
        .assert_json_path("report.frequent.0.cases", 2);
    Ok(())
}

async fn add_party(app: &Application, admin: &User, id: i64, name: &str, document: &str) -> Value {
    let added = app
        .post(path(id, "partes-contrarias"))
        .acting_as(admin)
        .json(json!({"party_name": name, "document": document}))
        .await;
    added.assert_ok();
    added.json()["report"].clone()
}

/// The CNPJ of the party comes with the mark, and then finds the same party under another spelling.
#[laravel::test]
async fn the_cnpj_marks_a_party_under_another_name(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    case_of(firm.id, None, BANK).await?;
    let (_, first) = super::opportunity(firm.id, "Kleber Queiroga Yamada").await?;
    add_party(&app, &admin, first, BANK, CNPJ).await;
    mark_from(&app, &admin, first, choice(BANK)).await.assert_ok();
    app.get(LIST)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("parties.0.has_document", true);

    case_of(firm.id, None, "Aurora Banco Múltiplo").await?;
    let (_, alone) = super::opportunity(firm.id, "Rui Meireles Lobo").await?;
    let silent = add_party(&app, &admin, alone, "Aurora Banco Múltiplo", CNPJ).await;
    assert_eq!(silent["hits"], json!([]), "{silent}");
    assert_eq!(silent["frequent"][0]["name"], BANK);

    case_of(firm.id, None, "Ana Dias Prates").await?;
    let (_, two) = super::opportunity(firm.id, "Ivo Peçanha Sales").await?;
    let warned = add_party(&app, &admin, two, "Aurora Banco Múltiplo; Ana Dias Prates", CNPJ).await;
    assert!(!warned["hits"].as_array().unwrap().is_empty(), "{warned}");
    Ok(())
}

/// Companies and public bodies only.
#[laravel::test]
async fn a_person_cannot_be_marked_by_cpf(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    client(firm.id, "Cliente Antigo Lima").await?;
    case_of(firm.id, None, "Ana Dias Prates").await?;
    let (_, id) = super::opportunity(firm.id, "Kleber Queiroga Yamada").await?;
    let found = add_party(&app, &admin, id, "Ana Dias Prates", "529.982.247-25").await;
    assert_eq!(found["hits"][0]["markable"], json!([]));
    mark_from(&app, &admin, id, choice("Ana Dias Prates"))
        .await
        .assert_status(409);

    case_of(firm.id, None, BANK).await?;
    let other = against(firm.id, "Rui Meireles Lobo", BANK).await?;
    let mut body = choice(BANK);
    body["cnpj"] = json!("529.982.247-25");
    mark_from(&app, &admin, other, body).await.assert_status(422);
    mark_from(&app, &admin, other, json!({"name": BANK, "reason": "  "}))
        .await
        .assert_status(422);
    Ok(())
}

fn with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", "test-only-old-key-for-frequent!!")
        .create()
}

#[laravel::test(app = with_previous_key)]
async fn the_key_rotation_covers_the_marks(app: Application) -> laravel::Result<()> {
    let admin = user("admin").await?;
    let (firm, _, _, _) = seeded().await?;
    let old = Encrypter::new("test-only-old-key-for-frequent!!", Cipher::Aes256Cbc)?;
    let reason = old.encrypt_string("Ré em muitos processos")?;
    let document = old.encrypt_string(CNPJ)?;
    db::query!(
        "INSERT INTO frequent_opposing_parties
             (firm_id, name, name_key, document, document_index, reason, marked_by_user_id)
         VALUES ({firm.id}, {BANK}, 'banco aurora austral', {document}, repeat('a', 64), {reason}, {admin.id})"
    )
    .insert()
    .await?;

    app.command("sealed:rotate-keys").await.assert_successful();
    let (reason, document, index) =
        db::query!("SELECT reason, document, document_index FROM frequent_opposing_parties WHERE firm_id = {firm.id}")
            .select_as::<(Encrypted<String>, Encrypted<String>, String)>()
            .await?
            .remove(0);
    assert!(!reason.uses_previous_key() && !document.uses_previous_key());
    assert_eq!(document.as_str(), CNPJ);
    assert_eq!(index, app::services::crm_conflicts::document_index(firm.id, CNPJ)?);
    Ok(())
}
