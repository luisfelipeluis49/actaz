//! A second case with the same CNJ number: a warning that the person can confirm (#519).

use super::*;

const NUMBER: &str = "1000123-35.2024.8.26.0100";
const CHECK: &str = "/erp/juridico/processos/mesmo-numero";

async fn case_with_number(firm: &Firm, title: &str, level: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: title,
        case_number: NUMBER,
        confidentiality_level: level,
    })
    .await
}

#[laravel::test]
async fn a_second_case_with_the_number_needs_a_confirmation(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let first = case_with_number(&f.firm_a, "Ação principal", "normal").await?;

    app.post(CHECK)
        .acting_as(&f.admin_a)
        .json(json!({ "case_number": NUMBER }))
        .await
        .assert_ok()
        .assert_json_path("cases.0.id", first.id)
        .assert_json_path("cases.0.title", "Ação principal")
        .assert_json_path("hidden", json!(null));

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(judicial_form("Recurso"))
        .await
        .assert_invalid(&["confirm_same_number"]);
    app.assert_database_count("legal_cases", 1).await;

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(with(judicial_form("Recurso"), "confirm_same_number", "1"))
        .await
        .assert_redirect();
    app.assert_database_count("legal_cases", 2).await;
    Ok(())
}

#[laravel::test]
async fn an_edit_asks_only_when_the_number_changes(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let first = case_with_number(&f.firm_a, "Ação principal", "normal").await?;
    case_with_number(&f.firm_a, "Recurso", "normal").await?;
    let other = create!(LegalCase::factory() { firm_id: f.firm_a.id, case_number: None::<String> }).await?;

    app.put(format!("/erp/juridico/cases/{}", first.id))
        .acting_as(&f.admin_a)
        .form(judicial_form("Novo título"))
        .await
        .assert_redirect();
    assert_eq!(LegalCase::find_or_fail(first.id).await?.title, "Novo título");
    app.put(format!("/erp/juridico/cases/{}", other.id))
        .acting_as(&f.admin_a)
        .form(judicial_form("Outro"))
        .await
        .assert_invalid(&["confirm_same_number"]);
    Ok(())
}

#[laravel::test]
async fn a_hidden_case_gives_a_neutral_warning_and_a_sealed_one_none(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let lawyer = lawyer(&f.firm_a).await?;
    let hidden = case_with_number(&f.firm_a, "Título reservado", "confidencial").await?;

    app.post(CHECK)
        .acting_as(&lawyer)
        .json(json!({ "case_number": NUMBER }))
        .await
        .assert_ok()
        .assert_dont_see("Título reservado")
        .assert_json_path("cases", json!([]));
    app.post("/erp/juridico/processos")
        .acting_as(&lawyer)
        .form(judicial_form("Meu caso"))
        .await
        .assert_invalid_messages(&[("confirm_same_number", "Fale com um administrador")]);

    // A sealed case doesn't exist for a person outside its list, and the other firm is never asked.
    hidden.delete().await?;
    let mut sealed = case_with_number(&f.firm_a, "Em segredo", "normal").await?;
    sealed.seal(f.admin_a.id).await?;
    case_with_number(&f.firm_b, "De outro escritório", "normal").await?;
    app.post(CHECK)
        .acting_as(&lawyer)
        .json(json!({ "case_number": NUMBER }))
        .await
        .assert_ok()
        .assert_json(json!({ "cases": [], "hidden": null }));
    Ok(())
}

#[laravel::test]
async fn the_check_needs_edit_rights_and_no_id_reveals_the_hidden_case(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let lawyer = lawyer(&f.firm_a).await?;
    let hidden = case_with_number(&f.firm_a, "Título reservado", "confidencial").await?;

    app.post(CHECK)
        .acting_as(&f.collaborator_a)
        .json(json!({ "case_number": NUMBER }))
        .await
        .assert_forbidden();
    for id in [hidden.id, hidden.id + 1] {
        let answer = app
            .post(CHECK)
            .acting_as(&lawyer)
            .json(json!({ "case_number": NUMBER, "case_id": id }))
            .await;
        answer
            .assert_ok()
            .assert_json_path("cases", json!([]))
            .assert_see("Fale com um administrador");
    }
    Ok(())
}
