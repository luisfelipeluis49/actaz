use super::*;

#[laravel::test]
async fn contacts_are_found_by_name_email_or_phone(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    contact(
        &office.firm,
        "João Araújo",
        Some("joao.araujo@exemplo.test"),
        Some("(11) 98765-4321"),
    )
    .await?;

    for typed in ["joao araujo", "exemplo.test", "98765-4321", "11987654321"] {
        assert_eq!(
            found(&app, &office.admin, "contatos", typed).await,
            ["João Araújo"],
            "typed: {typed}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn documents_are_found_by_title_and_the_disclosure_is_logged(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let id = document(&office.firm, &office.admin, "Procuração da Maria", None).await?;

    assert_eq!(
        found(&app, &office.admin, "documentos", "procuracao").await,
        ["Procuração da Maria"]
    );
    let views = VaultAccessLog::query()
        .filter(VaultAccessLog::document_id.eq(id) & VaultAccessLog::action.eq("view"))
        .get()
        .await?;
    assert_eq!(views.len(), 1);
    app.get(format!("/erp/juridico/documentos?documento={id}"))
        .acting_as(&office.admin)
        .await
        .assert_ok()
        .assert_see("Procuração da Maria");
    Ok(())
}

#[laravel::test]
async fn nothing_crosses_a_permission_or_a_sealed_case(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let client = contact(&office.firm, "Carlos Prado", None, None).await?;
    let mut sealed = case(&office.firm, "Inventário Prado", None, Some(&client)).await?;
    sealed.seal(office.admin.id).await?;
    document(&office.firm, &office.admin, "Partilha Prado", Some(sealed.id)).await?;

    assert!(found(&app, &office.lawyer, "documentos", "partilha").await.is_empty());
    assert!(found(&app, &office.lawyer, "processos", "prado").await.is_empty());

    let nobody = member_with_permissions(&office.firm, &[]).await?;
    for group in ["processos", "contatos", "documentos"] {
        assert!(found(&app, &nobody, group, "prado").await.is_empty(), "group: {group}");
    }
    Ok(())
}

#[laravel::test]
async fn another_firm_and_a_signed_out_person_get_nothing(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let other = Firm::factory().create().await?;
    contact(&other, "Segredo do Vizinho", None, None).await?;
    case(&other, "Segredo do Vizinho", None, None).await?;

    for group in ["processos", "contatos"] {
        assert!(
            found(&app, &office.admin, group, "vizinho").await.is_empty(),
            "group: {group}"
        );
    }
    app.post(SEARCH)
        .json(json!({ "q": "vizinho" }))
        .await
        .assert_status(401);
    Ok(())
}

#[laravel::test]
async fn a_case_a_contact_and_a_document_of_the_answer_open(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let client = contact(&office.firm, "Beatriz Nogueira", None, None).await?;
    case(&office.firm, "Revisão de contrato", None, Some(&client)).await?;
    document(&office.firm, &office.admin, "Contrato Nogueira", None).await?;

    assert_every_hit_opens(&app, &office.admin, "nogueira").await;
    Ok(())
}
