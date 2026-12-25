//! The whole table of ADR 0025: the contact and the opposing party of an opportunity against each of the eight sources.
//! CED arts. 19 to 21: a silent miss is the worst result.

use app::models::legal_case::CaseText;
use app::models::{Contact, LegalCase, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{db, model::update};
use serde_json::Value;

use super::{JUSTIFICATION, client, opportunity, path, seeded, stage};

/// The person of the single tests.
const PERSON: &str = "Joana Prudente Alcântara";
const OTHER: &str = "Zuleica Wanderley Xisto";

/// Each source with its own person: the name as it is stored, and as somebody types it later.
const SOURCES: [(&str, &str, &str); 8] = [
    ("contact", "Água Límpida Comércio S/A", "AGUA LIMPIDA COMERCIO"),
    ("lead_opponent", "Tomé Brandão Quevedo", "tome brandao quevedo"),
    ("case_opponent", "Construtora Íris Ltda.", "Construtora Iris EIRELI"),
    ("case_client", "Noêmia Valverde Rocha", "Noemia Valverde Rocha"),
    ("former_lead", "Hélio Damásio Pinto", "HELIO DAMASIO PINTO"),
    ("former_lead_opponent", "Fundação Mar Aberto", "Fundacao Mar Aberto"),
    ("former_client", "Úrsula Gusmão Leite", "ursula gusmao leite"),
    ("former_client_opponent", "Cerâmica Jatobá ME", "Ceramica Jatoba Ltda"),
];

pub(super) async fn opposing_party(firm_id: i64, opportunity_id: i64, name: &str) -> laravel::Result<()> {
    let key = app::services::crm_conflicts::normalize_name(name);
    db::query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key)
         VALUES ({firm_id}, {opportunity_id}, {name}, {key})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn former(firm_id: i64, kind: &str, subject: &str, party: &str) -> laravel::Result<()> {
    let subject = laravel::crypt::encrypt_string(subject)?;
    let names = laravel::crypt::encrypt_string("[]")?;
    let key = app::services::crm_conflicts::normalize_name(party);
    let parties = json!([{ "name_key": key, "document_index": null }]);
    let client = kind == "ex_cliente";
    let (purge_on, year) = ((!client).then_some("2031-12-04"), client.then_some(2026_i32));
    db::query!(
        "INSERT INTO crm_conflict_records
             (firm_id, kind, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on,
              engagement_start_year, engagement_end_year)
         VALUES ({firm_id}, {kind}, {subject}, {parties}, {names}, '2026-12-04', '2026-12-04', {purge_on}::text::date, {year}, {year})"
    )
    .insert()
    .await?;
    Ok(())
}

pub(super) async fn case_of(firm_id: i64, contact_id: Option<i64>, opponent: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() { firm_id: firm_id, contact_id: contact_id, opposing_party: opponent }).await
}

/// Puts the person into one source of the firm and nowhere else.
async fn put_into(source: &str, firm_id: i64, person: &str) -> laravel::Result<()> {
    match source {
        "contact" => drop(client(firm_id, person).await?),
        "lead_opponent" => {
            let (_, id) = opportunity(firm_id, OTHER).await?;
            opposing_party(firm_id, id, person).await?;
        }
        "case_opponent" => {
            let owner = client(firm_id, OTHER).await?;
            case_of(firm_id, Some(owner.id), person).await?;
        }
        "case_client" => {
            // A lead without an opposing party is not in the source "contact": only the link to the case counts.
            let owner = create!(Contact::factory() { firm_id: firm_id, name: person }).await?;
            case_of(firm_id, Some(owner.id), OTHER).await?;
        }
        "former_lead" => former(firm_id, "ex_lead", person, OTHER).await?,
        "former_lead_opponent" => former(firm_id, "ex_lead", OTHER, person).await?,
        "former_client" => former(firm_id, "ex_cliente", person, OTHER).await?,
        _ => former(firm_id, "ex_cliente", OTHER, person).await?,
    }
    Ok(())
}

pub(super) async fn report(app: &Application, actor: &User, id: i64) -> Value {
    let checked = app.post(path(id, "verificacoes-de-conflito")).acting_as(actor).await;
    checked.assert_ok();
    let report = checked.json()["report"].clone();
    assert_eq!(report["message"], Value::Null, "the check must be complete");
    report
}

fn sources_of(report: &Value) -> Vec<String> {
    let mut found: Vec<_> = report["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| format!("{}/{}", hit["side"].as_str().unwrap(), hit["source"].as_str().unwrap()))
        .collect();
    found.sort();
    found
}

/// What each cell must answer: `None` means that the pair is not a conflict of interests.
fn expected(source: &str) -> (Option<&'static str>, Option<&'static str>) {
    match source {
        "contact" => (None, Some("opposing_party/client")),
        "lead_opponent" => (Some("contact/lead_opponent"), None),
        "case_opponent" => (Some("contact/case_opponent"), Some("opposing_party/case_opponent")),
        "case_client" => (None, Some("opposing_party/case_client")),
        "former_lead" => (None, Some("opposing_party/former_lead_record")),
        "former_lead_opponent" => (Some("contact/former_lead_record"), None),
        "former_client" => (None, Some("opposing_party/former_client_record")),
        _ => (Some("contact/former_client_record"), None),
    }
}

async fn assert_cells(
    app: &Application,
    firm_id: i64,
    admin: &User,
    (source, stored, typed): (&str, &str, &str),
    (as_contact, as_party): (Option<&str>, Option<&str>),
) -> laravel::Result<()> {
    put_into(source, firm_id, stored).await?;
    let (_, by_contact) = opportunity(firm_id, typed).await?;
    let found = sources_of(&report(app, admin, by_contact).await);
    assert_eq!(
        found,
        Vec::from_iter(as_contact.map(str::to_owned)),
        "contact against {source}"
    );

    let (_, by_party) = opportunity(firm_id, "Kleber Queiroga Yamada").await?;
    opposing_party(firm_id, by_party, typed).await?;
    let found = sources_of(&report(app, admin, by_party).await);
    assert_eq!(
        found,
        Vec::from_iter(as_party.map(str::to_owned)),
        "opposing party against {source}"
    );
    Ok(())
}

#[laravel::test]
async fn every_cell_of_the_table_answers_as_decided(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    for source in SOURCES {
        assert_cells(&app, firm.id, &admin, source, expected(source.0)).await?;
    }
    Ok(())
}

/// The same table with every person marked as a frequent opposing party. One cell changes: the opposing party of the
/// subject against the opposing party of a registered case. A client, a lead and a former client stay conflicts.
#[laravel::test]
async fn a_mark_changes_one_cell_of_the_table_and_no_other(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    for source in SOURCES {
        super::frequent::mark(firm.id, &admin, source.2).await?;
        let (as_contact, as_party) = expected(source.0);
        let cells = (as_contact, as_party.filter(|_| source.0 != "case_opponent"));
        assert_cells(&app, firm.id, &admin, source, cells).await?;
    }
    Ok(())
}

async fn first_source(app: &Application, actor: &User, firm_id: i64, name: &str) -> laravel::Result<Value> {
    let (_, id) = opportunity(firm_id, name).await?;
    Ok(report(app, actor, id).await["hits"][0].clone())
}

#[laravel::test]
async fn a_new_lead_named_like_the_other_side_of_a_case_is_found(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    for (written, lead, kind) in [
        ("José Antônio Conceição", "JOSE ANTONIO CONCEICAO", "exact_name"),
        ("Metalúrgica Boa Vista S/A", "metalurgica boa vista ltda.", "exact_name"),
        (
            "Transportes Ipiranga Norte",
            "Transportes Ipirangas Norte",
            "similar_name",
        ),
        ("Rita Nogueira Salles e outros", "Rita Nogueira Salles", "exact_name"),
        (
            "Banco Aurora S.A.; Otávio Brandão Lins",
            "Otavio Brandao Lins",
            "exact_name",
        ),
        ("Clínica Santa Edwiges, Ivo Peçanha", "Ivo Pecanha", "exact_name"),
        (
            "Dalva Teixeira Mota e Saulo Teixeira Mota",
            "Saulo Teixeira Mota",
            "exact_name",
        ),
    ] {
        case_of(firm.id, None, written).await?;
        let hit = first_source(&app, &admin, firm.id, lead).await?;
        assert_eq!(hit["source"], "case_opponent", "{written} / {lead}");
        assert_eq!(
            (&hit["side"], &hit["kind"]),
            (&json!("contact"), &json!(kind)),
            "{written}"
        );
        assert_eq!(hit["name"], written);
    }
    Ok(())
}

#[laravel::test]
async fn the_win_of_a_lead_the_firm_acts_against_waits_for_a_reason(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    case_of(firm.id, None, PERSON).await?;
    let (_, id) = opportunity(firm.id, PERSON).await?;
    let won = stage(firm.id, "won").await?;
    let win = || {
        app.patch(path(id, "etapa"))
            .acting_as(&admin)
            .json(json!({"stage_id": won}))
    };
    win()
        .await
        .assert_status(409)
        .assert_json_path("hits.0.source", "case_opponent");
    let snapshot = report(&app, &admin, id).await["snapshot"].clone();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot": snapshot, "justification": JUSTIFICATION}))
        .await
        .assert_ok()
        .assert_json_path("report.unresolved", false);
    win().await.assert_redirect();
    Ok(())
}

/// The contact's own cases: the firm acts for them there, so neither side of their own case is a conflict.
#[laravel::test]
async fn the_own_cases_of_the_contact_are_no_conflict(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (contact, id) = opportunity(firm.id, PERSON).await?;
    case_of(firm.id, Some(contact.id), "Seguradora Horizonte Azul").await?;
    case_of(firm.id, Some(contact.id), PERSON).await?;
    opposing_party(firm.id, id, "Seguradora Horizonte Azul").await?;
    assert_eq!(report(&app, &admin, id).await["hits"], json!([]));
    Ok(())
}

#[laravel::test]
async fn a_case_of_another_firm_is_never_compared(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let foreign = create!(app::models::Firm::factory() {}).await?;
    case_of(foreign.id, None, PERSON).await?;
    let (_, id) = opportunity(firm.id, PERSON).await?;
    assert_eq!(report(&app, &admin, id).await["hits"], json!([]));
    Ok(())
}

async fn seal(mut case: LegalCase) -> laravel::Result<LegalCase> {
    let text = CaseText {
        title: "Título protegido".into(),
        case_number: None,
        opposing_party: Some(PERSON.into()),
        ..Default::default()
    };
    case.write_text(text, true).await?;
    Ok(case)
}

#[laravel::test]
async fn the_other_side_of_a_sealed_case_is_found_and_told_only_to_who_may_see_it(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let case = seal(create!(LegalCase::factory() { firm_id: firm.id }).await?).await?;
    let (_, id) = opportunity(firm.id, "joana prudente alcantara").await?;

    let told = report(&app, &lawyer, id).await;
    assert_restricted(&told);
    let seen = report(&app, &admin, id).await["hits"][0].clone();
    assert_eq!(seen["source"], "case_opponent");
    assert_eq!(seen["name"], PERSON);
    assert_eq!(
        (&seen["case_id"], &seen["title"]),
        (&json!(case.id), &json!("Título protegido"))
    );
    Ok(())
}

/// Only that a restricted case exists: no name, no case, no kind of match, and no way to clear it.
fn assert_restricted(report: &Value) {
    let hits = report["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["source"], "restricted_case");
    assert_eq!(hits[0]["name"], "Possível conflito com processo restrito");
    for field in ["case_id", "title", "number", "kind", "side"] {
        assert_eq!(hits[0][field], Value::Null, "{field}");
    }
    assert_eq!(
        (&report["unresolved"], &report["can_clear"]),
        (&json!(true), &json!(false))
    );
    let body = report.to_string();
    assert!(!body.contains("Joana") && !body.contains("protegido") && !body.contains("sigiloso"));
}

/// A confidential case is not sealed, but who is not on its list may not know about it either.
#[laravel::test]
async fn a_confidential_case_is_told_only_to_who_may_see_it(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let mut case = case_of(firm.id, None, PERSON).await?;
    update!(case {
        confidentiality_level: "confidencial",
        title: "Título reservado"
    })
    .await?;
    let (_, id) = opportunity(firm.id, PERSON).await?;
    assert_restricted(&report(&app, &lawyer, id).await);
    let seen = report(&app, &admin, id).await["hits"][0].clone();
    assert_eq!(
        (&seen["name"], &seen["title"]),
        (&json!(PERSON), &json!("Título reservado"))
    );
    Ok(())
}
