//! An opposing party is free text: "Bradesco S.A.; João Lima e outros". Each person in it is compared (ADR 0025).

use laravel::testing::prelude::*;
use serde_json::Value;

use super::cases::{check, form, register, status};
use super::matrix::{case_of, opposing_party, report};
use super::{client, opportunity, path, seeded};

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
        (
            "Comércio e Serviços Aurora Ltda; Bradesco S/A",
            vec![known[0], known[2]],
        ),
        (&format!("{}; Úrsula Gusmão Leite", long.join("; ")), vec![known[3]]),
    ];
    for (text, expected) in texts {
        let case = register(&app, &admin, form(text)).await?;
        let checked = check(&app, &admin, &case).await;
        let hits = checked.json()["report"]["hits"].clone();
        let mut found: Vec<_> = hits
            .as_array()
            .unwrap()
            .iter()
            .filter(|hit| hit["source"] == "client")
            .filter_map(|hit| hit["contact_id"].as_i64())
            .collect();
        found.sort_unstable();
        assert_eq!(found, expected, "{text}");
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
    for text in ["Ltda.", "-", "Outros"] {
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
