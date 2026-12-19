use super::{INTERACTION, seed_two_firms_and_users};
use app::models::{Contact, Firm, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn crm_encrypts_history_on_sensitive_pages_and_clears_it_on_logout(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, _) = seed_two_firms_and_users().await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    for path in [
        "/erp/crm/triagem".to_owned(),
        format!("/erp/crm/contacts/{}", contact.id),
    ] {
        let response = app.get(path).acting_as(&admin).await;
        let page = response
            .assert_ok()
            .assert_header_contains("Cache-Control", "no-store")
            .assert_inertia();
        assert!(page.page().encrypt_history);
    }
    let login = app
        .post("/login")
        .form([("email", admin.email.as_str()), ("password", "password")])
        .await;
    login.assert_redirect();
    let logout = app.post("/logout").with_cookies_from(&login).follow_redirects().await;
    assert!(
        logout
            .assert_ok()
            .assert_inertia()
            .component("Auth/Login")
            .page()
            .clear_history
    );
    Ok(())
}

#[laravel::test]
async fn crm_interactions_are_scoped_and_corrections_are_append_only(app: Application) -> laravel::Result<()> {
    let (firm, other_firm, admin, other_admin) = seed_two_firms_and_users().await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let other_contact = create!(Contact::factory() { firm_id: other_firm.id }).await?;
    let detail = format!("/erp/crm/contacts/{}", contact.id);
    let store = format!("{detail}/interactions");

    app.post(&store)
        .acting_as(&admin)
        .form(INTERACTION)
        .await
        .assert_redirect();
    let id = laravel::db::query!(
        "SELECT id FROM contact_interactions WHERE firm_id = {firm.id} AND contact_id = {contact.id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_other_firm_is_blocked(&app, &other_admin, &other_contact, &detail, &store, id).await;
    post_correction(&app, &admin, &store, &detail, id).await;
    assert_correction_redacts_history(&app, &admin, &detail, id).await?;
    assert_stored_ciphertext_and_audit(&app, &firm, &admin, &contact, id).await?;
    assert_history_is_append_only(&firm, id).await;
    Ok(())
}

async fn assert_other_firm_is_blocked(
    app: &Application,
    other_admin: &User,
    other_contact: &Contact,
    detail: &str,
    store: &str,
    id: i64,
) {
    app.get(detail).acting_as(other_admin).await.assert_not_found();
    app.post(store)
        .acting_as(other_admin)
        .form(INTERACTION)
        .await
        .assert_not_found();
    app.post(store)
        .acting_as(other_admin)
        .json(json!({ "summary": false }))
        .await
        .assert_not_found();
    app.post(format!("/erp/crm/contacts/{}/interactions", other_contact.id))
        .acting_as(other_admin)
        .json(json!({ "corrects_interaction_id": id, "summary": false }))
        .await
        .assert_not_found();
    assert_cross_firm_posts_are_blocked(app, other_admin, other_contact, store, id).await;
}

async fn assert_cross_firm_posts_are_blocked(
    app: &Application,
    other_admin: &User,
    other_contact: &Contact,
    store: &str,
    id: i64,
) {
    let correction = id.to_string();
    for (actor, url) in [
        (other_admin, store.to_owned()),
        (
            other_admin,
            format!("/erp/crm/contacts/{}/interactions", other_contact.id),
        ),
    ] {
        app.post(url)
            .acting_as(actor)
            .form(
                INTERACTION
                    .into_iter()
                    .chain([("corrects_interaction_id", correction.as_str())])
                    .collect::<Vec<_>>(),
            )
            .await
            .assert_not_found();
    }
}

async fn post_correction(app: &Application, admin: &User, store: &str, detail: &str, id: i64) {
    let correction = id.to_string();
    let mut corrected = INTERACTION;
    corrected[2].1 = "2026-12-02T09:00";
    corrected[3].1 = "Corrected legal summary";
    app.post(store)
        .acting_as(admin)
        .form(
            corrected
                .into_iter()
                .chain([("corrects_interaction_id", correction.as_str())])
                .collect::<Vec<_>>(),
        )
        .await
        .assert_redirect();
    app.post(store)
        .acting_as(admin)
        .from(detail)
        .form(
            corrected
                .into_iter()
                .chain([("corrects_interaction_id", correction.as_str())])
                .collect::<Vec<_>>(),
        )
        .await
        .assert_invalid(&["corrects_interaction_id"]);
}

async fn assert_correction_redacts_history(
    app: &Application,
    admin: &User,
    detail: &str,
    id: i64,
) -> laravel::Result<()> {
    let response = app.get(detail).acting_as(admin).await;
    response
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_inertia()
        .equals("interactions.data.0.corrects_interaction_id", id)
        .equals("interactions.data.0.summary", "Corrected legal summary")
        .equals("interactions.data.1.corrected", true)
        .equals("interactions.data.1.summary", "Private legal summary");
    let inertia = response.assert_inertia();
    let page = inertia.page();
    assert!(page.encrypt_history);
    assert_eq!(
        page.props["interactions"]["data"][1]["occurred_at"]
            .as_str()
            .unwrap()
            .parse::<laravel::time::Timestamp>()?,
        "2026-12-02T02:00:00Z".parse::<laravel::time::Timestamp>()?,
    );
    Ok(())
}

async fn assert_stored_ciphertext_and_audit(
    app: &Application,
    firm: &Firm,
    admin: &User,
    contact: &Contact,
    id: i64,
) -> laravel::Result<()> {
    let ciphertext =
        laravel::db::query!("SELECT summary FROM contact_interactions WHERE firm_id = {firm.id} AND id = {id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!ciphertext.contains("Private legal summary"));
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm.id, "user_id": admin.id, "action": "contact.interaction_logged",
            "subject_id": id,
            "metadata": { "contact_id": contact.id, "direction": "interna", "corrects_interaction_id": null },
        }),
    )
    .await;
    Ok(())
}

async fn assert_history_is_append_only(firm: &Firm, id: i64) {
    for statement in [
        "UPDATE contact_interactions SET direction = 'saida' WHERE firm_id = $1 AND id = $2",
        "DELETE FROM contact_interactions WHERE firm_id = $1 AND id = $2",
    ] {
        let result =
            laravel::db::transaction(async |tx| tx.query(statement).bind(firm.id).bind(id).statement().await).await;
        assert!(result.unwrap_err().to_string().contains("append-only"));
    }
    let missing_revocation = laravel::db::transaction(async |tx| {
        tx.query("UPDATE contact_interactions SET summary = NULL WHERE firm_id = $1 AND id = $2")
            .bind(firm.id)
            .bind(id)
            .statement()
            .await
    })
    .await;
    assert!(missing_revocation.unwrap_err().to_string().contains("check constraint"));

    let result = laravel::db::transaction(async |tx| tx.query("TRUNCATE contact_interactions").statement().await).await;
    assert!(result.unwrap_err().to_string().contains("append-only"));
}

#[laravel::test]
async fn crm_interactions_reject_nonunique_local_times(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, _) = seed_two_firms_and_users().await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let store = format!("/erp/crm/contacts/{}/interactions", contact.id);

    for local_time in ["2018-11-04T00:30", "2019-02-16T23:30"] {
        app.post(&store)
            .acting_as(&admin)
            .json(json!({
                "kind": "nota",
                "direction": "interna",
                "occurred_at": local_time,
                "summary": "Private legal summary",
            }))
            .await
            .assert_status(422)
            .assert_json_path(
                "errors.occurred_at.0",
                "Escolha um horário que exista e não se repita no fuso de São Paulo.",
            );
    }
    app.assert_database_missing(
        "contact_interactions",
        json!({ "firm_id": firm.id, "contact_id": contact.id }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn crm_interactions_limit_collaborators_to_administrative_work(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, _) = seed_two_firms_and_users().await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let supervised = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let detail = format!("/erp/crm/contacts/{}", contact.id);
    let store = format!("{detail}/interactions");
    let mut legal_call = INTERACTION;
    legal_call[0].1 = "ligacao";
    legal_call[1].1 = "saida";
    app.post(&store)
        .acting_as(&admin)
        .form(legal_call)
        .await
        .assert_redirect();

    assert_collaborator_entry_kinds(&app, &collaborator, &detail, &store).await;
    // A supervised member must link the entry to an opportunity they assist (ADR 0032).
    app.post(&store)
        .acting_as(&supervised)
        .form(INTERACTION)
        .await
        .assert_invalid(&["opportunity_id"]);
    assert_collaborator_view_is_restricted(&app, &collaborator, &detail).await?;
    assert_collaborator_cannot_correct(&app, &firm, &contact, &collaborator, &store).await?;
    app.get(&detail)
        .acting_as(&supervised)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_log_interactions", false);
    Ok(())
}

async fn assert_collaborator_entry_kinds(app: &Application, collaborator: &User, detail: &str, store: &str) {
    // EOAB art. 1º II: legal advice is reserved to lawyers. LGPD art. 6º III: expose only necessary metadata.
    for (kind, direction, scheduling, allowed) in [
        ("ligacao", "entrada", "1", false),
        ("email", "saida", "0", false),
        ("reuniao", "saida", "1", false),
        ("nota", "interna", "0", false),
        ("whatsapp", "saida", "1", false),
        ("ligacao", "saida", "1", true),
        ("email", "saida", "1", true),
        ("agendamento", "interna", "0", true),
        ("documentos", "entrada", "0", true),
    ] {
        let response = app
            .post(store)
            .acting_as(collaborator)
            .from(detail)
            .form([
                ("kind", kind),
                ("direction", direction),
                ("for_scheduling", scheduling),
                ("occurred_at", "2026-12-01T22:00"),
                ("summary", "Administrative summary"),
            ])
            .await;
        if allowed {
            response.assert_redirect();
        } else {
            response.assert_invalid(&["kind"]);
        }
    }
}

async fn assert_collaborator_view_is_restricted(
    app: &Application,
    collaborator: &User,
    detail: &str,
) -> laravel::Result<()> {
    let response = app.get(detail).acting_as(collaborator).await;
    let inertia = response.assert_ok().assert_inertia();
    inertia
        .equals("interactions.data.0.kind", "ligacao")
        .equals("interactions.data.1.summary", "Administrative summary");
    let page = inertia.page();
    let restricted = page.props["interactions"]["data"][0].as_object().unwrap();
    assert_eq!(restricted.len(), 3);
    assert!(restricted.contains_key("author"));
    assert!(restricted.contains_key("occurred_at"));
    assert!(!serde_json::to_string(&page.props)?.contains("Private legal summary"));
    Ok(())
}

async fn assert_collaborator_cannot_correct(
    app: &Application,
    firm: &Firm,
    contact: &Contact,
    collaborator: &User,
    store: &str,
) -> laravel::Result<()> {
    let id = laravel::db::query!(
        "SELECT min(id) FROM contact_interactions WHERE firm_id = {firm.id} AND contact_id = {contact.id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap()
    .to_string();
    app.post(store)
        .acting_as(collaborator)
        .form(
            INTERACTION
                .into_iter()
                .chain([("corrects_interaction_id", id.as_str())])
                .collect::<Vec<_>>(),
        )
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn crm_interactions_paginate_and_signal_inbound_replies(app: Application) -> laravel::Result<()> {
    use app::events::ContactInteractionLogged;

    let (firm, _, admin, _) = seed_two_firms_and_users().await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let detail = format!("/erp/crm/contacts/{}", contact.id);
    let summary = laravel::crypt::encrypt_string("Older entry")?;
    let oldest_id = laravel::db::query!(
        "INSERT INTO contact_interactions (firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary)
         SELECT {firm.id}, {contact.id}, {admin.id}, 'nota', 'interna', '2026-12-01T00:00:00Z', {summary}
         FROM generate_series(1, 20) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let events = laravel::event::fake().only::<ContactInteractionLogged>();
    let mut inbound = INTERACTION;
    inbound[0].1 = "email";
    inbound[1].1 = "entrada";
    app.post(format!("{detail}/interactions"))
        .acting_as(&admin)
        .form(inbound)
        .await
        .assert_redirect();
    events.assert_dispatched_times::<ContactInteractionLogged>(1);
    events.assert_dispatched_where::<ContactInteractionLogged>(|event| {
        event.firm_id == firm.id
            && event.contact_id == contact.id
            && event.direction == "entrada"
            && event.corrects_interaction_id.is_none()
    });

    assert_pages_are_ordered(&app, &admin, &detail, oldest_id).await;
    Ok(())
}

async fn assert_pages_are_ordered(app: &Application, admin: &User, detail: &str, oldest_id: i64) {
    let first = app.get(detail).acting_as(admin).await;
    let first_inertia = first.assert_ok().assert_inertia();
    first_inertia.equals("interactions.data.0.direction", "entrada");
    let page = &first_inertia.page().props["interactions"];
    assert_eq!(page["data"].as_array().unwrap().len(), 20);
    let next = page["next_page_url"].as_str().unwrap();
    assert!(next.ends_with("?page=2"));

    let second = app.get(format!("{detail}?page=2")).acting_as(admin).await;
    let second_inertia = second.assert_ok().assert_inertia();
    second_inertia
        .equals("interactions.data.0.id", oldest_id)
        .equals("interactions.next_page_url", serde_json::Value::Null);
    assert_eq!(
        second_inertia.page().props["interactions"]["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
