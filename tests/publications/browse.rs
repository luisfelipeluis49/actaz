use super::*;

#[laravel::test]
async fn guests_are_redirected_to_login(app: Application) -> laravel::Result<()> {
    app.get("/erp/juridico/publicacoes").await.assert_redirect();
    app.post("/erp/juridico/publicacoes/1/descarte").await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn the_inbox_lists_only_the_firms_publications(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.get("/erp/juridico/publicacoes")
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Publications/Index")
        .has_count("publications.data", 2)
        .missing("publications.data.0.raw_text")
        .missing("publications.data.0.raw_payload");

    app.get("/erp/juridico/publicacoes?status=all")
        .acting_as(&w.admin_b)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("publications.data", 1)
        .equals("publications.data.0.id", w.publication_b.id);

    Ok(())
}

#[laravel::test]
async fn each_inbox_filter_selects_its_own_set(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let (seen, dismissed, processed) = seed_filter_publications(&w).await?;
    let expectations: [(&str, Vec<i64>); 7] = [
        ("pending", vec![w.matched_a.id, w.unmatched_a.id, seen.id]),
        ("new", vec![w.matched_a.id, w.unmatched_a.id]),
        ("matched", vec![w.matched_a.id]),
        ("unmatched", vec![w.unmatched_a.id, seen.id]),
        ("dismissed", vec![dismissed.id]),
        ("processed", vec![processed.id]),
        (
            "all",
            vec![w.matched_a.id, w.unmatched_a.id, seen.id, dismissed.id, processed.id],
        ),
    ];

    for (filter, expected) in expectations {
        assert_inbox_filter(&app, &w, filter, expected).await;
    }

    Ok(())
}

/// One seen, one dismissed and one processed publication of firm A, besides the world's own.
async fn seed_filter_publications(w: &World) -> laravel::Result<(Publication, Publication, Publication)> {
    let seen = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        source_id: "900000003",
        seen_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let dismissed = create!(Publication::factory().dismissed() {
        firm_id: w.firm_a.id,
        source_id: "900000004",
    })
    .await?;
    let processed = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        source_id: "900000005",
        legal_case_id: Some(w.case_a.id),
        status: "processed",
    })
    .await?;
    Ok((seen, dismissed, processed))
}

/// The inbox under `filter` lists exactly the publication ids in `expected`, in any order.
async fn assert_inbox_filter(app: &Application, w: &World, filter: &str, mut expected: Vec<i64>) {
    expected.sort_unstable();
    app.get(format!("/erp/juridico/publicacoes?status={filter}"))
        .acting_as(&w.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("publications.data", |rows: Vec<serde_json::Value>| {
            let mut ids: Vec<i64> = rows.iter().filter_map(|r| r["id"].as_i64()).collect();
            ids.sort_unstable();
            ids == expected
        });
}

#[laravel::test]
async fn the_detail_shows_plain_text_and_marks_the_publication_seen(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.get(path(&w.matched_a))
        .acting_as(&w.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Publications/Show")
        .equals("publication.text", "Intimação sintética A.")
        .equals("publication.court_ref", "8.26")
        .equals("linked_case.id", w.case_a.id)
        .missing("publication.raw_text")
        .missing("publication.raw_payload")
        .equals("can_manage", false);

    let reloaded = Publication::find_or_fail(w.matched_a.id).await?;
    assert!(reloaded.seen_at.is_some());

    Ok(())
}

#[laravel::test]
async fn other_firms_publications_are_not_found(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let other = path(&w.publication_b);

    app.get(&other).acting_as(&w.admin_a).await.assert_status(404);
    app.post(format!("{other}/processo"))
        .acting_as(&w.admin_a)
        .form([("legal_case_id", w.case_a.id.to_string())])
        .await
        .assert_status(404);
    app.post(format!("{other}/descarte"))
        .acting_as(&w.admin_a)
        .form([("reason", "teste")])
        .await
        .assert_status(404);
    app.delete(format!("{other}/descarte"))
        .acting_as(&w.admin_a)
        .await
        .assert_status(404);
    app.post(format!("{other}/prazos"))
        .acting_as(&w.admin_a)
        .form(deadline_form())
        .await
        .assert_status(404);

    let untouched = Publication::find_or_fail(w.publication_b.id).await?;
    assert_eq!(untouched.status, "matched");
    assert!(untouched.seen_at.is_none());

    Ok(())
}

#[laravel::test]
async fn linking_to_a_case_marks_it_matched_by_hand(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.post(format!("{}/processo", path(&w.unmatched_a)))
        .acting_as(&w.admin_a)
        .form([("legal_case_id", w.case_a.id.to_string())])
        .await
        .assert_redirect();

    let linked = Publication::find_or_fail(w.unmatched_a.id).await?;
    assert_eq!(linked.legal_case_id, Some(w.case_a.id));
    assert_eq!(linked.status, "matched");
    assert_eq!(linked.match_reason.as_deref(), Some("manual"));
    assert_eq!(linked.matched_by_user_id, Some(w.admin_a.id));
    app.assert_database_has(
        "activity_log",
        json!({ "action": "publication.linked", "subject_id": linked.id, "user_id": w.admin_a.id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn another_firms_case_cannot_be_linked(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.post(format!("{}/processo", path(&w.unmatched_a)))
        .acting_as(&w.admin_a)
        .form([("legal_case_id", w.case_b.id.to_string())])
        .await
        .assert_invalid_messages(&[("legal_case_id", "Selecione um processo do escritório.")]);

    let unchanged = Publication::find_or_fail(w.unmatched_a.id).await?;
    assert_eq!(unchanged.legal_case_id, None);

    Ok(())
}

#[laravel::test]
async fn dismissing_needs_a_reason_and_can_be_undone(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let dismissal = format!("{}/descarte", path(&w.unmatched_a));

    app.post(&dismissal)
        .acting_as(&w.admin_a)
        .form([("reason", "")])
        .await
        .assert_invalid_messages(&[("reason", "Informe o motivo do descarte.")]);

    app.post(&dismissal)
        .acting_as(&w.admin_a)
        .form([("reason", "Processo de outro escritório")])
        .await
        .assert_redirect();
    let dismissed = Publication::find_or_fail(w.unmatched_a.id).await?;
    assert_eq!(dismissed.status, "dismissed");
    assert_eq!(
        dismissed.dismissed_reason.as_deref(),
        Some("Processo de outro escritório")
    );

    app.delete(&dismissal).acting_as(&w.admin_a).await.assert_redirect();
    let restored = Publication::find_or_fail(w.unmatched_a.id).await?;
    assert_eq!(restored.status, "unmatched");
    assert_eq!(restored.dismissed_reason, None);
    app.assert_database_has("activity_log", json!({ "action": "publication.restored" }))
        .await;

    Ok(())
}
