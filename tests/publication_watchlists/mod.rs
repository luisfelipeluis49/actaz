//! DJEN party-name and custom-term watchlist monitoring tests (#217).

mod lifecycle;
mod review;

use app::models::publication_watchlist::{KIND_CONTACT, KIND_CUSTOM_TERM, STATUS_PENDING_REVIEW};
use app::models::{
    Contact, Deadline, Firm, LegalCase, PublicationImportRun, PublicationWatchlist, PublicationWatchlistHit, User,
};
use app::services::publications::FakePublicationSource;
use app::services::publications::watchlist::import_watchlist_for_firm;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::{Value, json};

use crate::common::members::{ADMIN_EMAIL, member_with_permissions, seeded_firm, seeded_user};

pub(super) struct World {
    pub firm_a: Firm,
    pub admin_a: User,
    pub firm_b: Firm,
    pub contact_a: Contact,
    pub contact_b: Contact,
}

pub(super) async fn setup_world() -> laravel::Result<World> {
    let firm_a = seeded_firm().await?;
    let admin_a = seeded_user(ADMIN_EMAIL).await?;
    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório Watchlist",
        slug: "outro-escritorio-wl",
    })
    .await?;
    let contact_a = create!(Contact::factory() {
        firm_id: firm_a.id,
        name: "Maria Clara de Oliveira",
        contact_type: "client",
    })
    .await?;
    let contact_b = create!(Contact::factory() {
        firm_id: firm_b.id,
        name: "Carlos Eduardo Mendes",
        contact_type: "client",
    })
    .await?;
    Ok(World {
        firm_a,
        admin_a,
        firm_b,
        contact_a,
        contact_b,
    })
}

pub(super) fn djen_item(id: i64, party_name: &str, texto: &str, cnj: &str) -> Value {
    json!({
        "id": id,
        "data_disponibilizacao": "2026-12-01",
        "siglaTribunal": "TJSP",
        "tipoComunicacao": "Intimação",
        "nomeOrgao": "1ª Vara Cível",
        "texto": texto,
        "numero_processo": cnj,
        "link": "https://example.invalid/pub",
        "ativo": true,
        "destinatarios": [{ "nome": party_name, "polo": "A" }],
        "destinatarioadvogados": []
    })
}

async fn seed_two_watchlists(w: &World) -> laravel::Result<()> {
    create!(PublicationWatchlist {
        firm_id: w.firm_a.id,
        kind: KIND_CONTACT,
        contact_id: Some(w.contact_a.id),
        term: w.contact_a.name.clone(),
        purpose_note: None,
        active: true,
        created_by_user_id: Some(w.admin_a.id),
    })
    .await?;
    create!(PublicationWatchlist {
        firm_id: w.firm_a.id,
        kind: KIND_CUSTOM_TERM,
        contact_id: None,
        term: "Falência Acme Ltda",
        purpose_note: Some("Monitoramento preventivo de recuperação judicial do cliente".to_string()),
        active: true,
        created_by_user_id: Some(w.admin_a.id),
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn imports_contact_and_custom_term_watchlists_offline_and_idempotently(_: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let cases_before = LegalCase::query()
        .filter(LegalCase::firm_id.eq(w.firm_a.id))
        .count()
        .await?;
    let deadlines_before = Deadline::query()
        .filter(Deadline::firm_id.eq(w.firm_a.id))
        .count()
        .await?;
    seed_two_watchlists(&w).await?;

    let source = FakePublicationSource::new(vec![
        djen_item(
            501,
            "MARIA CLARA DE OLIVEIRA",
            "<p>Intimação da parte autora para manifestação.</p>",
            "10001233520248260100",
        ),
        djen_item(
            502,
            "TERCEIRO QUALQUER",
            "<p>Decretada a Falência Acme Ltda nos termos da Lei 11.101.</p>",
            "10001233520248260100",
        ),
    ]);

    let first = import_watchlist_for_firm(w.firm_a.id, &source, date(2026, 11, 28), date(2026, 12, 2)).await?;
    assert_eq!(first.queries, 2);
    assert_eq!(first.hits_inserted, 2);

    let second = import_watchlist_for_firm(w.firm_a.id, &source, date(2026, 11, 28), date(2026, 12, 2)).await?;
    assert_eq!(second.hits_inserted, 0, "duplicate import must be idempotent");

    assert_hits_and_audit_redaction(&w, cases_before, deadlines_before).await
}

async fn assert_hits_and_audit_redaction(w: &World, cases_before: u64, deadlines_before: u64) -> laravel::Result<()> {
    let hits = PublicationWatchlistHit::query()
        .filter(PublicationWatchlistHit::firm_id.eq(w.firm_a.id))
        .get()
        .await?;
    assert_eq!(hits.len(), 2);
    for hit in &hits {
        assert_eq!(hit.status, STATUS_PENDING_REVIEW);
        assert!(hit.homonym_warning);
        assert!(!hit.homonym_confirmed);
        assert!(hit.legal_case_id.is_none());
    }

    assert_eq!(
        LegalCase::query()
            .filter(LegalCase::firm_id.eq(w.firm_a.id))
            .count()
            .await?,
        cases_before
    );
    assert_eq!(
        Deadline::query()
            .filter(Deadline::firm_id.eq(w.firm_a.id))
            .count()
            .await?,
        deadlines_before
    );
    assert_import_runs_redacted(w.firm_a.id).await
}

async fn assert_import_runs_redacted(firm_id: i64) -> laravel::Result<()> {
    let runs = PublicationImportRun::query()
        .filter(PublicationImportRun::firm_id.eq(firm_id))
        .get()
        .await?;
    assert!(!runs.is_empty());
    for run in &runs {
        let lower = run.query_key.to_lowercase();
        assert!(!lower.contains("maria"), "PII leaked in query_key: {}", run.query_key);
        assert!(!lower.contains("acme"), "term leaked in query_key: {}", run.query_key);
        assert!(run.query_key.starts_with("party:") || run.query_key.starts_with("term:"));
    }
    Ok(())
}

#[laravel::test]
async fn enforces_lgpd_purpose_limitation_and_tenant_isolation_on_http(app: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let url = "/erp/juridico/publicacoes/monitoramento-nomes";

    let index_res = app.get(url).acting_as(&w.admin_a).await;
    index_res.assert_ok();
    index_res.assert_header("cache-control", "private, no-store");

    // Foreign-firm contact -> uniform 404.
    app.post(url)
        .acting_as(&w.admin_a)
        .json(json!({ "kind": "contact", "contact_id": w.contact_b.id }))
        .await
        .assert_not_found();

    // Missing purpose_note or short term -> 422.
    app.post(url)
        .acting_as(&w.admin_a)
        .json(json!({ "kind": "custom_term", "term": "Falência Acme Ltda" }))
        .await
        .assert_unprocessable();
    app.post(url)
        .acting_as(&w.admin_a)
        .json(json!({ "kind": "custom_term", "term": "Acme", "purpose_note": "Monitoramento preventivo" }))
        .await
        .assert_unprocessable();
    Ok(())
}

#[laravel::test]
async fn creates_toggles_and_deletes_watchlist_entry(app: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let url = "/erp/juridico/publicacoes/monitoramento-nomes";

    app.post(url)
        .acting_as(&w.admin_a)
        .json(json!({
            "kind": "custom_term",
            "term": "Falência Acme Ltda",
            "purpose_note": "Monitoramento preventivo de recuperação judicial"
        }))
        .await
        .assert_redirect();

    let wl = PublicationWatchlist::query()
        .filter(PublicationWatchlist::firm_id.eq(w.firm_a.id))
        .first_or_fail()
        .await?;
    assert!(wl.active);

    app.post(format!("{url}/{}/alternar", wl.id))
        .acting_as(&w.admin_a)
        .await
        .assert_redirect();
    assert!(!PublicationWatchlist::find_or_fail(wl.id).await?.active);

    app.delete(format!("{url}/{}", wl.id))
        .acting_as(&w.admin_a)
        .await
        .assert_redirect();
    assert!(PublicationWatchlist::find(wl.id).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn rejects_contact_term_override_and_unauthorized_id_probing(app: Application) -> laravel::Result<()> {
    let w = setup_world().await?;
    let url = "/erp/juridico/publicacoes/monitoramento-nomes";

    // Blocker 2: kind=contact must not accept arbitrary free-form term override.
    app.post(url)
        .acting_as(&w.admin_a)
        .json(json!({ "kind": "contact", "contact_id": w.contact_a.id, "term": "Terceiro Sem Relação" }))
        .await
        .assert_unprocessable();

    // Matching contact name (or omitted term) succeeds and stores contact.name.trim().
    app.post(url)
        .acting_as(&w.admin_a)
        .json(json!({ "kind": "contact", "contact_id": w.contact_a.id, "term": w.contact_a.name }))
        .await
        .assert_redirect();
    let wl = PublicationWatchlist::query()
        .filter(PublicationWatchlist::firm_id.eq(w.firm_a.id) & PublicationWatchlist::contact_id.eq(w.contact_a.id))
        .first_or_fail()
        .await?;
    assert_eq!(wl.term, w.contact_a.name.trim());

    // Should-fix 5: viewer without law.publications.manage gets 403 even for non-existent IDs.
    let viewer = member_with_permissions(&w.firm_a, &["law.publications.view"]).await?;
    app.post(format!("{url}/999999/alternar"))
        .acting_as(&viewer)
        .await
        .assert_forbidden();
    app.delete(format!("{url}/999999"))
        .acting_as(&viewer)
        .await
        .assert_forbidden();
    Ok(())
}
