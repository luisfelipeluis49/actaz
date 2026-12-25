//! Frequent opposing parties (ADR 0025): what a mark silences, what it leaves alone and what it says.

use app::models::User;
use app::services::crm_conflicts::{Offer, mark_frequent, normalize_name, unmark_frequent};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::Value;

use super::cases::{form, register, status};
use super::matrix::{case_of, opposing_party, report};
use super::{JUSTIFICATION, opportunity, path, seeded, stage};

const BANK: &str = "Banco Aurora Austral";
const BANK_SUIT: &str = "Banco Aurora Austral S.A.";
const PERSON: &str = "Joana Prudente Alcântara";

pub(super) async fn mark(firm_id: i64, actor: &User, name: &str) -> laravel::Result<()> {
    let offer = Offer {
        name: name.to_owned(),
        key: normalize_name(name),
        cnpj: None,
    };
    mark_frequent(firm_id, actor, &offer, "Ré em muitos processos", None).await
}

/// An opportunity of a new lead against `party`.
pub(super) async fn against(firm_id: i64, lead: &str, party: &str) -> laravel::Result<i64> {
    let (_, id) = opportunity(firm_id, lead).await?;
    opposing_party(firm_id, id, party).await?;
    Ok(id)
}

fn kinds(report: &Value) -> Vec<String> {
    let hits = report["hits"].as_array().unwrap().iter();
    let mut kinds: Vec<_> = hits
        .map(|hit| {
            format!(
                "{} {}",
                hit["source"].as_str().unwrap(),
                hit["kind"].as_str().unwrap_or("-")
            )
        })
        .collect();
    kinds.sort();
    kinds
}

#[laravel::test]
async fn only_the_equal_name_is_silent_never_a_similar_one(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    mark(firm.id, &admin, BANK).await?;
    case_of(firm.id, None, BANK_SUIT).await?;
    case_of(firm.id, None, "Banco Aurora Austral Leasing").await?;

    let equal = against(firm.id, "Kleber Queiroga Yamada", "BANCO AURORA AUSTRAL LTDA.").await?;
    let found = report(&app, &admin, equal).await;
    assert_eq!(
        kinds(&found),
        ["case_opponent similar_name"],
        "only the leasing company"
    );
    assert_eq!(found["hits"][0]["name"], "Banco Aurora Austral Leasing");
    assert_eq!(found["frequent"], json!([{"name": BANK, "cases": 1}]));

    let other = against(firm.id, "Rui Meireles Lobo", "Banco Aurora Austral Leasing").await?;
    let found = report(&app, &admin, other).await;
    assert_eq!(kinds(&found).len(), 2, "the leasing company is not marked: {found}");
    assert_eq!(found["frequent"], json!([]));
    Ok(())
}

/// The opposing party of the subject, the one of the registered case, and whether the case still warns.
const SEVERAL: [(&str, &str, bool); 9] = [
    ("Banco Aurora Austral e outros", BANK_SUIT, false),
    (BANK, "Banco Aurora Austral, CNPJ nº 11.222.333/0001-81", false),
    (
        "Banco Aurora Austral (réu)",
        "Banco Aurora Austral; Ana Dias Prates",
        false,
    ),
    (
        "Banco Aurora Austral; Rui Costa Neves",
        "Banco Aurora Austral; Ana Dias Prates",
        false,
    ),
    ("Banco Aurora Austral; Ana Dias Prates", BANK, false),
    (
        "Banco Aurora Austral; Ana Dias Prates",
        "Banco Aurora Austral; Ana Dias Prates",
        true,
    ),
    ("Ana Dias Prates", "Banco Aurora Austral, Ana Dias Prates", true),
    (
        "Banco Aurora Austral e Serviços",
        "Banco Aurora Austral e Serviços",
        true,
    ),
    ("Banco Aurora Austral & Cia", "Banco Aurora Austral & Cia", true),
];

/// In a text with several parties only the marked one is silent.
#[laravel::test]
async fn a_text_with_several_parties_warns_about_the_others(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    mark(firm.id, &admin, BANK).await?;
    for (subject, registered, warns) in SEVERAL {
        let case = case_of(firm.id, None, registered).await?;
        let id = against(firm.id, "Kleber Queiroga Yamada", subject).await?;
        let found = report(&app, &admin, id).await;
        let hits = found["hits"].as_array().unwrap();
        let of_case = hits.iter().filter(|hit| hit["case_id"] == json!(case.id)).count();
        assert_eq!(of_case, usize::from(warns), "{subject} / {registered}: {found}");
        db::query!("DELETE FROM legal_cases WHERE id = {case.id}")
            .delete()
            .await?;
    }
    Ok(())
}

/// A whole name that holds a comma and "e" is one party: its parts are silent with it.
#[laravel::test]
async fn the_parts_of_a_marked_name_are_silent_with_it(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let finance = "Aurora Crédito, Financiamento e Investimento S.A.";
    mark(firm.id, &admin, finance).await?;
    case_of(firm.id, None, finance).await?;
    let id = against(firm.id, "Kleber Queiroga Yamada", finance).await?;
    let found = report(&app, &admin, id).await;
    assert_eq!(found["hits"], json!([]), "{found}");
    assert_eq!(found["frequent"][0]["cases"], 1);
    Ok(())
}

async fn win(app: &Application, actor: &User, firm_id: i64, id: i64) -> laravel::Result<()> {
    let won = stage(firm_id, "won").await?;
    app.patch(path(id, "etapa"))
        .acting_as(actor)
        .json(json!({"stage_id": won}))
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn a_silent_party_does_not_block_the_win_and_warns_again_without_the_mark(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    mark(firm.id, &admin, BANK).await?;
    case_of(firm.id, None, BANK_SUIT).await?;
    let id = against(firm.id, "Kleber Queiroga Yamada", BANK).await?;
    assert_eq!(report(&app, &admin, id).await["unresolved"], false);

    let mark_id = db::query!("SELECT id FROM frequent_opposing_parties WHERE firm_id = {firm.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert!(unmark_frequent(firm.id, &admin, mark_id).await?);
    let found = report(&app, &admin, id).await;
    assert_eq!(kinds(&found), ["case_opponent exact_name"]);
    assert_eq!(found["frequent"], json!([]));

    mark(firm.id, &admin, BANK).await?;
    win(&app, &admin, firm.id, id).await
}

async fn clear(app: &Application, actor: &User, id: i64, snapshot: &Value) {
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(actor)
        .json(json!({"snapshot": snapshot, "justification": JUSTIFICATION}))
        .await
        .assert_ok()
        .assert_json_path("report.unresolved", false);
}

/// The fingerprint of a match is that of the first pair of names, marked or not, so a clearance outlives a mark.
#[laravel::test]
async fn a_clearance_stays_valid_when_a_party_is_marked_and_unmarked(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    case_of(firm.id, None, &format!("{PERSON}; {BANK}")).await?;
    let id = against(firm.id, "Kleber Queiroga Yamada", &format!("{BANK}; {PERSON}")).await?;
    let snapshot = report(&app, &admin, id).await["snapshot"].clone();
    clear(&app, &admin, id, &snapshot).await;

    mark(firm.id, &admin, BANK).await?;
    let marked = report(&app, &admin, id).await;
    assert_eq!(marked["hits"][0]["cleared"], true, "{marked}");
    db::query!("DELETE FROM frequent_opposing_parties WHERE firm_id = {firm.id}")
        .delete()
        .await?;
    let unmarked = report(&app, &admin, id).await;
    assert_eq!(unmarked["hits"][0]["cleared"], true, "{unmarked}");
    Ok(())
}

async fn named_in_dossier(app: &Application, actor: &User, case_id: i64, names: Value) {
    app.get(format!("/erp/juridico/cases/{case_id}"))
        .acting_as(actor)
        .await
        .assert_inertia()
        .equals("conflict_frequent_parties", names);
}

/// A new case saves only the status of its check. The dossier it lands on names the frequent party all the same, and never
/// for a similar name.
#[laravel::test]
async fn the_dossier_of_a_new_case_names_its_frequent_party(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    mark(firm.id, &admin, BANK).await?;
    case_of(firm.id, None, BANK_SUIT).await?;

    let case = register(&app, &admin, form(BANK_SUIT)).await?;
    assert_eq!(status(&case).await?.as_deref(), Some("clear"));
    named_in_dossier(&app, &admin, case.id, json!([BANK])).await;

    let similar = register(&app, &admin, form("Banco Aurora Austral Leasing")).await?;
    named_in_dossier(&app, &admin, similar.id, json!([])).await;
    Ok(())
}
