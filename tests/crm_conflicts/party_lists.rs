//! An opposing party is free text: "Bradesco S.A.; João Lima e outros". Each person in it is compared (ADR 0025).

use laravel::testing::prelude::*;
use serde_json::Value;

use super::cases::{check, form, register, status};
use super::matrix::{case_of, opposing_party, report};
use super::{client, opportunity, path, seeded};

fn clients_in(hits: &Value) -> Vec<i64> {
    let hits = hits.as_array().unwrap().iter();
    let mut found: Vec<_> = hits
        .filter(|hit| hit["source"] == "client")
        .filter_map(|hit| hit["contact_id"].as_i64())
        .collect();
    found.sort_unstable();
    found
}

#[laravel::test]
async fn every_person_in_a_list_is_compared(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let known = [
        client(firm.id, "Bradesco").await?.id,
        client(firm.id, "Ana Reis Quevedo").await?.id,
        client(firm.id, "Comércio e Serviços Aurora Ltda.").await?.id,
        client(firm.id, "Úrsula Gusmão Leite").await?.id,
    ];
    let long = (1..=12).map(|n| format!("Terceiro Fulano{n}")).collect::<Vec<_>>();
    let texts = [
        ("Bradesco S.A. e outros", vec![known[0]]),
        ("Tomé Brandão / Ana Reis Quevedo", vec![known[1]]),
        ("Tomé Brandão & Ana Reis Quevedo", vec![known[1]]),
        ("Ana Reis Quevedo, brasileira, CPF nº 123.456.789-00", vec![known[1]]),
        (
            "Bradesco S.A. CNPJ 12.345.678/0001-90 e Ana Reis Quevedo",
            vec![known[0], known[1]],
        ),
        ("Tomé Brandão contra Ana Reis Quevedo", vec![known[1]]),
        (
            "Comércio e Serviços Aurora Ltda; Bradesco S/A",
            vec![known[0], known[2]],
        ),
        (&format!("{}; Úrsula Gusmão Leite", long.join("; ")), vec![known[3]]),
    ];
    for (text, expected) in texts {
        let case = register(&app, &admin, form(text)).await?;
        let checked = check(&app, &admin, &case).await;
        assert_eq!(clients_in(&checked.json()["report"]["hits"]), expected, "{text}");
        assert_eq!(status(&case).await?.as_deref(), Some("possible"), "{text}");
    }
    Ok(())
}

/// The list of an opportunity, and the lists that a new lead is compared with.
#[laravel::test]
async fn a_list_is_split_wherever_it_is_stored(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let known = client(firm.id, "Hélio Damásio Pinto").await?;
    let (_, id) = opportunity(firm.id, "Pessoa Atendida Primeiro").await?;
    app.post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name": "Banco Aurora S.A.; Hélio Damásio Pinto e outros"}))
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.source", "client")
        .assert_json_path("report.hits.0.contact_id", known.id);

    let (_, other) = opportunity(firm.id, "Pessoa Atendida Depois").await?;
    opposing_party(firm.id, other, "Cerâmica Jatobá; Tomé Brandão Quevedo").await?;
    case_of(firm.id, None, "Fundação Mar Aberto / Tomé Brandão Quevedo").await?;
    former_lead_against(firm.id, "Construtora Íris Ltda., Tomé Brandão Quevedo").await?;
    let (_, new_lead) = opportunity(firm.id, "Tomé Brandão Quevedo").await?;
    let hits = report(&app, &admin, new_lead).await["hits"].clone();
    let mut sources: Vec<_> = hits
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["source"].as_str().unwrap().to_owned())
        .collect();
    sources.sort_unstable();
    assert_eq!(sources, ["case_opponent", "former_lead_record", "lead_opponent"]);
    Ok(())
}

/// "Espólio de João Lima" is João Lima, on either side and without anybody else in the text.
#[laravel::test]
async fn a_title_before_the_only_name_hides_nobody(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    for (of_client, of_party) in [
        ("Ana Reis Quevedo", "Herdeiros de Ana Reis Quevedo"),
        ("Espólio de Úrsula Gusmão Leite", "Úrsula Gusmão Leite"),
        ("Cerâmica Jatobá Ltda.", "Massa falida de Cerâmica Jatobá Ltda"),
    ] {
        let known = client(firm.id, of_client).await?;
        let case = register(&app, &admin, form(of_party)).await?;
        let checked = check(&app, &admin, &case).await;
        assert_eq!(clients_in(&checked.json()["report"]["hits"]), [known.id], "{of_party}");
    }
    for (stored, lead) in [
        ("Espólio de Tomé Brandão Quevedo", "Tomé Brandão Quevedo"),
        ("Noêmia Valverde Rocha", "Espólio de Noêmia Valverde Rocha"),
    ] {
        case_of(firm.id, None, stored).await?;
        let (_, id) = opportunity(firm.id, lead).await?;
        let hits = report(&app, &admin, id).await["hits"].clone();
        assert_eq!(hits[0]["source"], "case_opponent", "{lead}");
    }
    Ok(())
}

/// As the erasure of a lead stores it: the names in one encrypted list, in the order of the keys.
async fn former_lead_against(firm_id: i64, party: &str) -> laravel::Result<()> {
    let subject = laravel::crypt::encrypt_string("Noêmia Valverde Rocha")?;
    let names = laravel::crypt::encrypt_string(&json!([party]).to_string())?;
    let key = app::services::crm_conflicts::normalize_name(party);
    let parties = json!([{ "name_key": key, "document_index": null }]);
    laravel::db::query!(
        "INSERT INTO crm_conflict_records
             (firm_id, kind, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on)
         VALUES ({firm_id}, 'ex_lead', {subject}, {parties}, {names}, '2026-12-04', '2026-12-04', '2031-12-04')"
    )
    .insert()
    .await?;
    Ok(())
}

/// "-" is not somebody without a conflict: the page says that only the client was compared.
#[laravel::test]
async fn an_opposing_party_without_a_name_is_never_clear(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let person = client(firm.id, "Noêmia Valverde Rocha").await?;
    for text in [
        "Ltda.",
        "-",
        "Outros",
        "N/A",
        "Não informado",
        "A definir",
        "Desconhecido",
        "Sem parte contrária",
        "Não há",
        "Em apuração",
    ] {
        let mut with_client = form(text);
        with_client["contact_id"] = json!(person.id);
        let case = register(&app, &admin, with_client).await?;
        assert_eq!(status(&case).await?.as_deref(), Some("partial"), "{text}");
        check(&app, &admin, &case)
            .await
            .assert_json_path("report.unnamed_party", true);
        let alone = register(&app, &admin, form(text)).await?;
        assert_eq!(status(&alone).await?, None, "{text}");
        check(&app, &admin, &alone)
            .await
            .assert_json_path("report", Value::Null);
    }
    Ok(())
}

/// The opposing party of an opportunity may say nothing too.
#[laravel::test]
async fn a_party_of_an_opportunity_without_a_name_is_told(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (_, id) = opportunity(firm.id, "Noêmia Valverde Rocha").await?;
    opposing_party(firm.id, id, "Não informado").await?;
    assert_eq!(report(&app, &admin, id).await["unnamed_party"], true);
    Ok(())
}

/// How lawyers write two people. `Z` stands for the client that must be found, `T` for somebody unknown.
const LISTS: [&str; 26] = [
    "T; Z",
    "T, Z",
    "T\nZ",
    "T e Z",
    "T & Z",
    "T / Z",
    "T/Z",
    "Z/T",
    "T e/ou Z",
    "Z e/ou T",
    "T x Z",
    "T X Z",
    "T vs Z",
    "T vs. Z",
    "T c/ Z",
    "1) T 2) Z",
    "1. T 2. Z",
    "a) T b) Z",
    "T - Z",
    "T – Z",
    "T + Z",
    "T representado por Z",
    "T, neste ato representada por seu sócio Z",
    "T e sua esposa Z",
    "Z e outros (3)",
    "Espólio de Z",
];

/// The companies with a short or a common name, in the texts that lost them.
const COMPANIES: [(&str, &str); 6] = [
    ("C&A Ltda.", "C&A; João Carlos Pereira"),
    (
        "Transportes e Logística",
        "Transportes e Logística S.A.; João Carlos Pereira",
    ),
    ("99 Tecnologia", "99 Tecnologia Ltda.; João Carlos Pereira"),
    ("C&A Ltda.", "João Carlos Pereira/C&A"),
    ("C&A Ltda.", "João Carlos Pereira e C&A"),
    ("Oi S.A.", "Oi S/A/João Carlos Pereira"),
];

/// The check of the page, for each way to write a list: the client is found, and the result is never "no conflict".
#[laravel::test]
async fn a_client_is_found_in_every_kind_of_list(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let mut known = std::collections::HashMap::new();
    let mut texts = Vec::new();
    for list in LISTS {
        let text = list.replace('Z', "Zenaide Frota Quevedo").replace('T', "Tomé Brandão");
        texts.push(("Zenaide Frota Quevedo", text));
    }
    texts.extend(COMPANIES.map(|(name, text)| (name, text.to_owned())));
    for (name, _) in &texts {
        if !known.contains_key(name) {
            known.insert(*name, client(firm.id, name).await?.id);
        }
    }
    for (name, text) in texts {
        let case = case_of(firm.id, None, &text).await?;
        let checked = check(&app, &admin, &case).await;
        checked.assert_ok().assert_json_path("status", "possible");
        let hits = checked.json()["report"]["hits"].clone();
        let is_found = |hit: &Value| hit["source"] == "client" && hit["contact_id"] == known[name];
        assert!(hits.as_array().unwrap().iter().any(is_found), "{text:?}: {hits}");
    }
    Ok(())
}
