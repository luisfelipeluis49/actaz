use app::models::Deadline;
use app::services::crm_conflicts::{Offer, mark_frequent, normalize_name};
use laravel::time::civil;

use super::*;

const LIST: &str = "/erp/juridico/processos";
const PAGES: [&str; 18] = [
    "/erp",
    "/erp/juridico/agenda",
    "/erp/juridico/prazos",
    "/erp/juridico/publicacoes",
    "/erp/juridico/monitoramento",
    "/erp/juridico/peticionamento",
    "/erp/juridico/documentos",
    "/erp/juridico/cofre",
    "/erp/juridico/modelos",
    "/erp/juridico/agentes",
    "/erp/juridico/assinaturas",
    "/erp/juridico/audiencias-pericias",
    "/erp/juridico/processos-parados",
    "/erp/juridico/vencimentos",
    "/erp/juridico/domicilio",
    "/erp/financeiro",
    "/erp/financeiro/faturamento",
    "/erp/horas",
];

/// The titles in the list of cases, in its order.
async fn listed(app: &Application, user: &User, query: &str) -> Vec<String> {
    let page = app.get(format!("{LIST}{query}")).acting_as(user).await;
    let page = page.assert_ok().assert_inertia();
    let rows = page.prop("cases.data").and_then(Value::as_array).expect("rows");
    rows.iter()
        .map(|row| row["title"].as_str().expect("title").to_owned())
        .collect()
}

#[laravel::test]
async fn the_list_keeps_the_case_and_shows_every_other_one(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    create!(LegalCase::factory() { firm_id: office.firm.id, title: "Cobrança" }).await?;

    let mut titles = listed(&app, &office.admin, "").await;
    titles.sort();
    assert_eq!(titles, ["Cobrança", PLACEHOLDER]);
    assert_eq!(
        listed(&app, &office.admin, &format!("?q={NUMBER}")).await,
        [PLACEHOLDER],
        "the index of the number still finds the case"
    );
    let found = app
        .get(format!("{LIST}?q={NUMBER}"))
        .acting_as(&office.admin)
        .await
        .assert_inertia();
    found.equals("cases.data.0.has_unreadable_text", true);
    app.get(case_path(&case))
        .acting_as(&office.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("legal_case.title", PLACEHOLDER)
        .equals("legal_case.has_unreadable_text", true)
        .equals("legal_case.case_number", Value::Null)
        .equals("confidentiality.is_sealed", true);
    Ok(())
}

/// The fault is no way to learn that the case exists.
#[laravel::test]
async fn somebody_who_did_not_see_the_case_still_does_not(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    create!(LegalCase::factory() { firm_id: office.firm.id, title: "Cobrança" }).await?;

    assert_eq!(listed(&app, &office.lawyer, "").await, ["Cobrança"]);
    assert!(listed(&app, &office.lawyer, &format!("?q={NUMBER}")).await.is_empty());
    app.get(case_path(&case))
        .acting_as(&office.lawyer)
        .await
        .assert_not_found();
    app.post("/erp/busca")
        .json(json!({ "q": "ilegível" }))
        .acting_as(&office.lawyer)
        .await
        .assert_ok()
        .assert_dont_see("legível:");
    Ok(())
}

/// The pages and selects that name cases: none of them may answer with an error.
#[laravel::test]
async fn the_other_pages_that_name_cases_open(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (case, _) = unreadable_case(&office).await?;
    create!(Deadline::factory() {
        firm_id: office.firm.id,
        legal_case_id: case.id,
        title: "Contestação",
        soft_deadline: civil::date(2027, 3, 9),
        fatal_deadline: civil::date(2027, 3, 11),
    })
    .await?;
    let new_deadline = format!("/erp/juridico/prazos/novo?processo={}", case.id);
    let mut failed = Vec::new();
    for path in PAGES.into_iter().chain([new_deadline.as_str()]) {
        let page = app.get(path).acting_as(&office.admin).await;
        if page.status() != 200 {
            failed.push((path, page.status()));
        }
        // A page answers 200 also when one of its blocks fails.
        page.assert_nothing_reported();
    }
    assert!(failed.is_empty(), "{failed:?}");
    app.get("/erp/juridico/prazos")
        .acting_as(&office.admin)
        .await
        .assert_see(PLACEHOLDER)
        .assert_see("Contestação");
    Ok(())
}

/// The page of a case names its frequent opposing parties. Of a text that no key opens it says nothing, and it opens.
#[laravel::test]
async fn an_unreadable_party_is_no_frequent_party(app: Application) -> laravel::Result<()> {
    const BANK: &str = "Banco Aurora Austral";
    let office = office().await?;
    let offer = Offer {
        name: BANK.to_owned(),
        key: normalize_name(BANK),
        cnpj: None,
    };
    mark_frequent(office.firm.id, &office.admin, &offer, "Ré em muitos processos", None).await?;
    let mut case = create!(LegalCase::factory() {
        firm_id: office.firm.id,
        title: TITLE,
        opposing_party: Some(BANK.to_owned()),
    })
    .await?;
    case.seal(office.admin.id).await?;
    let named = async |names: Value| {
        let page = app.get(case_path(&case)).acting_as(&office.admin).await;
        page.assert_ok()
            .assert_inertia()
            .equals("conflict_frequent_parties", names);
    };
    named(json!([BANK])).await;
    let lost = lost()?;
    db::query!("UPDATE legal_cases SET sealed_text = {lost} WHERE id = {case.id}")
        .update()
        .await?;
    named(json!([])).await;
    Ok(())
}
