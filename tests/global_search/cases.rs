use super::*;

const CNJ: &str = "1000123-35.2024.8.26.0100";

#[laravel::test]
async fn a_case_is_found_by_title_client_opposing_party_or_number(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let client = contact(&office.firm, "Maria Ferreira", None, None).await?;
    let mut wanted = case(&office.firm, "Ação de cobrança", Some(CNJ), Some(&client)).await?;
    update!(wanted {
        opposing_party: Some("Construtora Araújo Ltda".to_string()),
    })
    .await?;

    for typed in [
        "acao",
        "COBRANÇA",
        "ferreira",
        "araujo",
        CNJ,
        "10001233520248260100",
        "1000123-35",
        "cobranca ferreira",
    ] {
        assert_eq!(
            found(&app, &office.lawyer, "processos", typed).await,
            ["Ação de cobrança"],
            "typed: {typed}"
        );
    }
    assert!(
        found(&app, &office.lawyer, "processos", "cobranca silva")
            .await
            .is_empty()
    );
    assert!(found(&app, &office.lawyer, "processos", "100%").await.is_empty());
    Ok(())
}

#[laravel::test]
async fn the_case_list_search_ignores_accents(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    case(&office.firm, "Ação de despejo", None, None).await?;
    case(&office.firm, "Ação de alimentos", None, None).await?;

    let version = crate::common::inertia::asset_version(&app).await;
    let response = app
        .get("/erp/juridico/processos?q=acao+despejo")
        .header("x-inertia", "true")
        .header("x-inertia-version", &version)
        .acting_as(&office.lawyer)
        .await;
    let page = response.assert_ok().json().to_string();
    assert!(page.contains("Ação de despejo"), "{page}");
    assert!(!page.contains("Ação de alimentos"), "{page}");
    Ok(())
}

#[laravel::test]
async fn a_sealed_case_is_found_only_by_who_may_see_it(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let client = contact(&office.firm, "Joana Prado", None, None).await?;
    let mut sealed = case(&office.firm, "Guarda dos filhos", None, Some(&client)).await?;
    sealed.seal(office.admin.id).await?;

    assert!(found(&app, &office.lawyer, "processos", "joana prado").await.is_empty());
    CaseMember::add(office.firm.id, sealed.id, office.lawyer.id, Some(office.admin.id)).await?;
    assert_eq!(
        found(&app, &office.lawyer, "processos", "joana prado").await,
        ["Guarda dos filhos"]
    );
    // The title is ciphertext, as on the case list.
    assert!(found(&app, &office.lawyer, "processos", "guarda").await.is_empty());
    assert!(
        SealedCaseView::query()
            .filter(SealedCaseView::legal_case_id.eq(sealed.id))
            .get()
            .await?
            .is_empty()
    );
    Ok(())
}
