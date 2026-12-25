//! The cases of a client on the client's page, and "Novo processo" from there (#519).

use super::*;

async fn client(firm: &Firm, contact_type: &str) -> laravel::Result<Contact> {
    create!(Contact::factory() {
        firm_id: firm.id,
        name: "Marina Teste",
        contact_type: contact_type,
    })
    .await
}

async fn case_of(firm: &Firm, client: &Contact, title: &str, status: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: client.id,
        title: title,
        status: status,
    })
    .await
}

#[laravel::test]
async fn the_client_page_lists_only_the_cases_the_person_may_open(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let marina = client(&f.firm_a, "client").await?;
    case_of(&f.firm_a, &marina, "Encerrado", "closed").await?;
    case_of(&f.firm_a, &marina, "Em andamento", "active").await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: marina.id,
        title: "Reservado",
        confidentiality_level: "confidencial",
        responsible_user_id: f.admin_a.id,
    })
    .await?;
    let someone_else = client(&f.firm_a, "client").await?;
    case_of(&f.firm_a, &someone_else, "De outra pessoa", "active").await?;

    let page = format!("/erp/crm/contacts/{}", marina.id);
    app.get(&page)
        .acting_as(&f.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("client_cases", 2)
        .equals("client_cases.0.title", "Em andamento")
        .equals("client_cases.1.title", "Encerrado");
    app.get(&page)
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("client_cases", 3);
    Ok(())
}

#[laravel::test]
async fn the_client_page_says_nothing_about_a_sealed_case(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let marina = client(&f.firm_a, "client").await?;
    let mut sealed = case_of(&f.firm_a, &marina, "Em segredo", "active").await?;
    sealed.seal(f.admin_a.id).await?;
    let page = format!("/erp/crm/contacts/{}", marina.id);
    app.get(&page)
        .acting_as(&f.collaborator_a)
        .await
        .assert_ok()
        .assert_dont_see("segredo de justiça")
        .assert_inertia()
        .has_count("client_cases", 0);
    app.get(&page)
        .acting_as(&f.admin_a)
        .await
        .assert_inertia()
        .has_count("client_cases", 1);
    Ok(())
}

#[laravel::test]
async fn a_new_case_starts_with_the_client_but_not_with_a_lead(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let marina = client(&f.firm_a, "client").await?;
    let lead = client(&f.firm_a, "lead").await?;
    let foreign = client(&f.firm_b, "client").await?;
    let form = |id: i64| format!("/erp/juridico/processos/novo?cliente={id}");

    app.get(form(marina.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("suggestion.contact_id", marina.id);
    app.get(form(lead.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("suggestion", json!(null));
    app.get(form(foreign.id)).acting_as(&f.admin_a).await.assert_not_found();
    Ok(())
}
