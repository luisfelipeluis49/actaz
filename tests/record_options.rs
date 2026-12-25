//! The case and contact search behind the pickers of the forms (#398): who is offered what, how it is found, and in
//! which order.

use app::models::{CaseMember, Contact, Firm, LegalCase, User};
use app::services::payments;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, member, member_with_permissions, seeded_firm, seeded_user};
use crate::common::parse::instant;

const CASES: &str = "/erp/opcoes/processos";
const CONTACTS: &str = "/erp/opcoes/contatos";
const CITIES: &str = "/erp/opcoes/municipios";
const CNJ: &str = "1000123-35.2024.8.26.0100";
const CNJ_DIGITS: &str = "10001233520248260100";

struct Office {
    firm: Firm,
    /// Sees every case.
    admin: User,
    /// Sees a sealed case only from its allow-list.
    lawyer: User,
}

async fn office() -> laravel::Result<Office> {
    Ok(Office {
        firm: seeded_firm().await?,
        admin: seeded_user(ADMIN_EMAIL).await?,
        lawyer: seeded_user(LAWYER_EMAIL).await?,
    })
}

async fn contact(firm: &Firm, name: &str) -> laravel::Result<Contact> {
    create!(Contact::factory() {
        firm_id: firm.id,
        name: name,
        email: None::<String>,
    })
    .await
}

async fn case(firm: &Firm, title: &str, number: Option<&str>, client: Option<&Contact>) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: title,
        case_number: number.map(str::to_owned),
        contact_id: client.map(|client| client.id),
    })
    .await
}

/// What the picker gets for the typed text.
async fn options(app: &Application, user: &User, path: &str, typed: &str) -> Value {
    let typed = typed.replace('%', "%25").replace('+', "%2B").replace(' ', "+");
    let response = app.get(format!("{path}?q={typed}")).acting_as(user).await;
    response.assert_ok().json()["options"].clone()
}

/// Each of the `texts`, typed alone, gives exactly the `expected` options.
async fn assert_options(app: &Application, user: &User, path: &str, texts: &[&str], expected: &Value) {
    for typed in texts {
        assert_eq!(
            options(app, user, path, typed).await,
            *expected,
            "{path}, typed: {typed}"
        );
    }
}

fn labels(options: &Value) -> Vec<&str> {
    let options = options.as_array().expect("a list of options");
    options
        .iter()
        .map(|option| option["label"].as_str().expect("a label"))
        .collect()
}

#[laravel::test]
async fn a_case_is_found_by_its_title_client_or_number(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let client = contact(&office.firm, "Conceição Araújo").await?;
    let debt = case(&office.firm, "Ação de cobrança", Some(CNJ), Some(&client)).await?;
    let estate = case(&office.firm, "Inventário Prado", None, None).await?;
    let user = &office.lawyer;

    let debt = json!([{
        "id": debt.id,
        "label": "Ação de cobrança",
        "detail": format!("{CNJ} · Conceição Araújo"),
        "is_sealed": false,
    }]);
    let words = ["acao", "COBRANÇA", "cobranca acao", "conceicao", "cobrança araujo"];
    assert_options(&app, user, CASES, &words, &debt).await;
    let numbers = [CNJ, CNJ_DIGITS, "1000123-35", "1000123", "35.2024", "352024"];
    assert_options(&app, user, CASES, &numbers, &debt).await;

    let estate = json!([{ "id": estate.id, "label": "Inventário Prado", "detail": null, "is_sealed": false }]);
    assert_options(&app, user, CASES, &["prado"], &estate).await;
    let nothing = ["cobrança prado", "penhora", "%", "_", "1000124"];
    assert_options(&app, user, CASES, &nothing, &json!([])).await;
    // Too long for any title: it must not be taken for an empty search, which answers with the recent ones.
    assert_options(&app, user, CASES, &["a".repeat(256).as_str()], &json!([])).await;
    Ok(())
}

#[laravel::test]
async fn a_sealed_case_is_offered_only_to_who_may_see_it(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let client = contact(&office.firm, "Conceição Araújo").await?;
    let mut sealed = case(&office.firm, "Investigação de paternidade", Some(CNJ), Some(&client)).await?;
    sealed.seal(office.admin.id).await?;
    let user = &office.lawyer;

    let ways = ["", "araujo", CNJ, CNJ_DIGITS];
    assert_options(&app, user, CASES, &ways, &json!([])).await;

    CaseMember::add(office.firm.id, sealed.id, user.id, Some(office.admin.id)).await?;
    let offered = json!([{
        "id": sealed.id,
        "label": "Investigação de paternidade",
        "detail": format!("{CNJ} · Conceição Araújo"),
        "is_sealed": true,
    }]);
    assert_options(&app, user, CASES, &ways, &offered).await;
    // The database has only the ciphertext of its title and number, and a placeholder that is not its title.
    let unsearchable = ["paternidade", "processo sigiloso", "1000123"];
    assert_options(&app, user, CASES, &unsearchable, &json!([])).await;
    Ok(())
}

#[laravel::test]
async fn a_contact_is_found_by_name_email_or_phone_and_never_by_its_document(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (firm_id, admin_id) = (office.firm.id, office.admin.id);
    let person = create!(Contact::factory() {
        firm_id: firm_id,
        name: "Conceição Araújo",
        email: Some("ceica@exemplo.com.br".to_string()),
        phone: Some("+5511987654321".to_string()),
    })
    .await?;
    let membership = member(firm_id, admin_id).await?;
    payments::save_payer_document(firm_id, person.id, "cpf", "52998224725", membership, admin_id).await?;
    let user = &office.lawyer;

    let offered = json!([{ "id": person.id, "label": "Conceição Araújo", "detail": "ceica@exemplo.com.br" }]);
    let words = ["conceicao", "ARAÚJO conce", "ceica@exemplo"];
    assert_options(&app, user, CONTACTS, &words, &offered).await;
    let numbers = ["(11) 98765-4321", "+55 11", "987654321"];
    assert_options(&app, user, CONTACTS, &numbers, &offered).await;
    // An answer to a document would tell whose number it is.
    let nothing = ["529.982.247-25", "52998224725", "conceição prado", "zulmira", "%"];
    assert_options(&app, user, CONTACTS, &nothing, &json!([])).await;
    Ok(())
}

#[laravel::test]
async fn the_detail_of_a_contact_is_its_phone_when_it_has_no_email(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let mut person = contact(&office.firm, "Conceição Araújo").await?;
    assert_eq!(
        options(&app, &office.lawyer, CONTACTS, "").await[0]["detail"],
        json!(null)
    );

    update!(person {
        phone: Some("+5511987654321".to_string()),
    })
    .await?;
    assert_eq!(
        options(&app, &office.lawyer, CONTACTS, "").await[0]["detail"],
        "+5511987654321"
    );
    Ok(())
}

#[laravel::test]
async fn other_firms_and_anonymised_contacts_are_never_offered(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let other = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let foreign = contact(&other, "Conceição Araújo").await?;
    case(&other, "Ação de cobrança", Some(CNJ), Some(&foreign)).await?;
    let mut anonymised = contact(&office.firm, "Conceição Prado").await?;
    update!(anonymised {
        anonymized_at: Some(laravel::now().timestamp()),
    })
    .await?;

    let texts = ["", "conceicao", "cobranca", CNJ, CNJ_DIGITS];
    for path in [CASES, CONTACTS] {
        assert_options(&app, &office.admin, path, &texts, &json!([])).await;
    }
    Ok(())
}

#[laravel::test]
async fn the_best_match_comes_first_and_then_the_most_recent(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let names = [
        "Ana Prado",
        "Mariana Alves",
        "Maria Ana Reis",
        "Ana Beatriz",
        "Juliana Dias",
    ];
    for (hour, name) in names.into_iter().enumerate() {
        app.travel_to(instant(&format!("2027-03-10T1{hour}:00:00Z")));
        contact(&office.firm, name).await?;
    }

    assert_eq!(
        labels(&options(&app, &office.lawyer, CONTACTS, "ana").await),
        [
            "Ana Beatriz",
            "Ana Prado",
            "Maria Ana Reis",
            "Juliana Dias",
            "Mariana Alves"
        ]
    );
    let newest_first: Vec<&str> = names.into_iter().rev().collect();
    assert_eq!(labels(&options(&app, &office.lawyer, CONTACTS, "").await), newest_first);
    Ok(())
}

#[laravel::test]
async fn the_case_changed_last_comes_first_when_nothing_is_typed(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    app.travel_to(instant("2027-03-10T12:00:00Z"));
    let mut older = case(&office.firm, "Inventário", None, None).await?;
    case(&office.firm, "Usucapião", None, None).await?;
    assert_eq!(
        labels(&options(&app, &office.lawyer, CASES, "").await),
        ["Usucapião", "Inventário"]
    );

    app.travel_to(instant("2027-03-10T13:00:00Z"));
    update!(older {
        status: "archived".to_string(),
    })
    .await?;
    assert_eq!(
        labels(&options(&app, &office.lawyer, CASES, "").await),
        ["Inventário", "Usucapião"]
    );
    Ok(())
}

#[laravel::test]
async fn at_most_twenty_records_are_offered(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    for n in 1..=21 {
        contact(&office.firm, &format!("Cliente {n}")).await?;
        case(&office.firm, &format!("Cobrança {n}"), None, None).await?;
    }

    for (path, typed) in [(CASES, ""), (CASES, "cobranca"), (CONTACTS, ""), (CONTACTS, "cliente")] {
        let offered = options(&app, &office.lawyer, path, typed).await;
        assert_eq!(labels(&offered).len(), 20, "{path}, typed: {typed}");
    }
    Ok(())
}

#[laravel::test]
async fn each_search_needs_the_permission_of_its_module(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    for (permission, allowed, refused) in [
        ("law.cases.view", CASES, CONTACTS),
        ("crm.contacts.view", CONTACTS, CASES),
    ] {
        let user = member_with_permissions(&office.firm, &[permission]).await?;
        app.get(allowed)
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_header("cache-control", "private, no-store");
        app.get(refused).acting_as(&user).await.assert_forbidden();
    }
    Ok(())
}

/// The picker reads the status: a login page would look like a server without this search.
#[laravel::test]
async fn a_guest_gets_a_status_and_not_the_login_page(app: Application) -> laravel::Result<()> {
    for path in [CASES, CONTACTS] {
        app.get(path)
            .header("accept", "application/json")
            .await
            .assert_unauthorized();
    }
    Ok(())
}

#[laravel::test]
async fn cities_are_found_without_accents_and_with_their_state(app: Application) -> laravel::Result<()> {
    let f = office().await?;
    let found = options(&app, &f.lawyer, CITIES, "sao paulo").await;
    assert_eq!(
        found[0],
        serde_json::json!({ "id": 3_550_308, "label": "São Paulo/SP", "detail": null })
    );
    let found = options(&app, &f.lawyer, CITIES, "bom jesus/pi").await;
    assert_eq!(found[0]["label"], "Bom Jesus/PI");
    assert_eq!(options(&app, &f.lawyer, CITIES, "").await, serde_json::json!([]));
    Ok(())
}
