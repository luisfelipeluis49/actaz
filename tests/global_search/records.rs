use app::models::sealed_case_view::{SURFACE_SEARCH, SURFACE_VAULT};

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

/// The list and its CSV export find what the menu finds, also without accents and with the words in another order.
#[laravel::test]
async fn the_contact_list_searches_without_accents(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    contact(
        &office.firm,
        "João Araújo",
        Some("ja@exemplo.test"),
        Some("(11) 98765-4321"),
    )
    .await?;
    contact(&office.firm, "Joana Prado", None, None).await?;

    for typed in ["joao", "ARAUJO+João", "ja@exemplo", "11987654321"] {
        let page = app
            .get(format!("/erp/crm/contacts?q={typed}"))
            .acting_as(&office.admin)
            .await;
        let page = page.assert_ok().assert_inertia();
        let names: Vec<_> = page
            .prop("contacts.data")
            .and_then(|rows| rows.as_array())
            .expect("contacts")
            .iter()
            .map(|row| row["name"].clone())
            .collect();
        assert_eq!(names, ["João Araújo"], "typed: {typed}");
    }
    app.get("/erp/crm/contacts.csv?q=joao")
        .acting_as(&office.admin)
        .await
        .assert_ok()
        .assert_see("João Araújo")
        .assert_dont_see("Joana Prado");
    app.get("/erp/crm/contacts?q=100%25")
        .acting_as(&office.admin)
        .await
        .assert_inertia()
        .equals("contacts.data", json!([]));
    Ok(())
}

#[laravel::test]
async fn a_document_found_by_title_is_logged_as_viewed_only_when_it_is_opened(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let mut sealed = case(&office.firm, "Inventário Prado", None, None).await?;
    sealed.seal(office.admin.id).await?;
    let id = document(&office.firm, &office.admin, "Procuração da Maria", Some(sealed.id)).await?;

    assert_eq!(
        found(&app, &office.admin, "documentos", "procuracao").await,
        ["Procuração da Maria"]
    );
    assert_eq!(views(id, sealed.id).await?, (0, 0), "a title is not the document");
    app.get(format!("/erp/juridico/documentos?documento={id}"))
        .acting_as(&office.admin)
        .await
        .assert_ok()
        .assert_see("Procuração da Maria");
    assert_eq!(views(id, sealed.id).await?, (1, 1));
    Ok(())
}

async fn searches(case_id: i64) -> laravel::Result<u64> {
    SealedCaseView::query()
        .filter(SealedCaseView::legal_case_id.eq(case_id) & SealedCaseView::surface.eq(SURFACE_SEARCH))
        .count()
        .await
}

#[laravel::test]
async fn titles_shown_from_a_sealed_case_are_logged_once_for_each_search(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let mut sealed = case(&office.firm, "Inventário Prado", None, None).await?;
    sealed.seal(office.admin.id).await?;
    let ordinary = case(&office.firm, "Cobrança Lima", None, None).await?;
    for (title, case_id) in [
        ("Procuração da Maria", sealed.id),
        ("Procuração do João", sealed.id),
        ("Procuração do Lima", ordinary.id),
    ] {
        document(&office.firm, &office.admin, title, Some(case_id)).await?;
    }

    assert_eq!(found(&app, &office.admin, "documentos", "procuracao").await.len(), 3);
    assert_eq!((searches(sealed.id).await?, searches(ordinary.id).await?), (1, 0));
    assert_eq!(
        found(&app, &office.admin, "documentos", "procuracao joao").await.len(),
        1
    );
    assert_eq!(searches(sealed.id).await?, 2);
    // Nothing of the sealed case is shown here, so nothing is logged.
    assert_eq!(
        found(&app, &office.admin, "documentos", "procuracao lima").await.len(),
        1
    );
    assert!(
        found(&app, &office.lawyer, "documentos", "procuracao maria")
            .await
            .is_empty()
    );
    assert_eq!(searches(sealed.id).await?, 2);
    Ok(())
}

/// How often the log has the document as viewed, and the sealed case as disclosed in the Vault.
async fn views(document_id: i64, case_id: i64) -> laravel::Result<(usize, usize)> {
    let documents = VaultAccessLog::query()
        .filter(VaultAccessLog::document_id.eq(document_id) & VaultAccessLog::action.eq("view"))
        .get()
        .await?;
    let cases = SealedCaseView::query()
        .filter(SealedCaseView::legal_case_id.eq(case_id) & SealedCaseView::surface.eq(SURFACE_VAULT))
        .get()
        .await?;
    Ok((documents.len(), cases.len()))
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
