use app::models::{Firm, User};
use laravel::db::query;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

use super::{MINIMUMS, TEMPLATES, base, draft, oab, setup, terms};

#[laravel::test]
async fn cc_arts_427_428_expire_after_last_local_day_and_log_once(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator, _, opportunity) = setup(&app).await?;
    oab(firm.id, admin.id).await?;
    app.travel_to("2027-04-01T15:00:00Z".parse::<Timestamp>()?);
    let proposal = draft(&app, &admin, &opportunity).await?;
    let href = format!("{}/{}", base(opportunity.id), proposal.id);
    send_proposal(&app, &admin, &href).await;

    for (instant, status) in [
        ("2027-05-04T02:59:59Z", "sent"),
        ("2027-05-04T03:00:00Z", "expired"),
        ("2027-05-04T23:59:59Z", "expired"),
    ] {
        app.travel_to(instant.parse::<Timestamp>()?);
        app.get(&href)
            .acting_as(&collaborator)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("proposal.status", status);
    }
    app.post(format!("{href}/aceitar"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(422);
    let count = query!(
        "SELECT count(*) FROM activity_log WHERE firm_id = {firm.id} AND subject_id = {proposal.id}
        AND action = 'proposal.expired'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(count, Some(1));
    Ok(())
}

async fn send_proposal(app: &Application, admin: &User, href: &str) {
    app.patch(href)
        .acting_as(admin)
        .json(json!({"terms": terms()}))
        .await
        .assert_redirect();
    let response = app.get(href).acting_as(admin).await;
    let digest = response.assert_inertia().prop("digest").unwrap().clone();
    app.post(format!("{href}/enviar"))
        .acting_as(admin)
        .json(json!({"digest": digest, "confirmations": ["minimum_unverified"]}))
        .await
        .assert_redirect();
}

#[laravel::test]
async fn eoab_art_1_gates_pricing_drafts_and_issuance_and_hides_cross_firm_before_validation(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, collaborator, supervised, opportunity) = setup(&app).await?;
    let base = base(opportunity.id);
    let proposal = draft(&app, &admin, &opportunity).await?;
    let href = format!("{base}/{}", proposal.id);
    for staff in [&collaborator, &supervised] {
        assert_staff_is_gated_from_pricing(&app, staff, &base, &href).await;
    }

    let foreign = Firm::factory().create().await?;
    let records = seed_foreign_records(foreign.id, admin.id).await?;
    assert_foreign_parents_are_hidden(&app, &admin, &base, proposal.id, &records).await;
    assert_malformed_payloads_still_answer_404(&app, &admin, &base, &href, records.minimum).await;
    assert_ne!(firm.id, foreign.id);
    Ok(())
}

async fn assert_staff_is_gated_from_pricing(app: &Application, staff: &User, base: &str, href: &str) {
    app.get(base)
        .acting_as(staff)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("versions", 0);
    app.get(href).acting_as(staff).await.assert_status(404);
    app.get(format!("{href}/imprimir"))
        .acting_as(staff)
        .await
        .assert_status(404);
    app.post(format!("{base}/calculo"))
        .acting_as(staff)
        .json(json!({}))
        .await
        .assert_status(403);
    app.post(base)
        .acting_as(staff)
        .json(json!({"template_id": "invalid"}))
        .await
        .assert_status(403);
    app.post(format!("{href}/enviar"))
        .acting_as(staff)
        .json(json!({}))
        .await
        .assert_status(403);
    app.post(format!("{href}/aceitar"))
        .acting_as(staff)
        .json(json!({}))
        .await
        .assert_status(403);
    app.get(MINIMUMS).acting_as(staff).await.assert_status(403);
    app.get(TEMPLATES).acting_as(staff).await.assert_status(403);
}

/// Another firm's proposal records, ids as inserted.
struct ForeignRecords {
    opportunity: i64,
    template: i64,
    minimum: i64,
    proposal: i64,
}

async fn seed_foreign_opportunity(foreign_id: i64) -> laravel::Result<i64> {
    let contact_id = query!(
        "INSERT INTO contacts (firm_id, name, contact_type, source, legal_basis, status)
        VALUES ({foreign_id}, 'Outro contato', 'lead', 'manual', 'lgpd_7_v', 'active') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok(query!(
        "INSERT INTO opportunities (firm_id, contact_id, stage_id, title)
        SELECT {foreign_id}, {contact_id}, id, 'Outra oportunidade' FROM funnel_stages
        WHERE firm_id = {foreign_id} AND position = 1 RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

async fn seed_foreign_records(foreign_id: i64, admin_id: i64) -> laravel::Result<ForeignRecords> {
    let opportunity = seed_foreign_opportunity(foreign_id).await?;
    let template = query!(
        "INSERT INTO proposal_templates (firm_id, name, defaults)
        VALUES ({foreign_id}, 'Outro modelo', '') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let minimum = query!(
        "INSERT INTO seccional_fee_minimums (firm_id, uf, service, minimum_cents)
         VALUES ({foreign_id}, 'SP', 'Outro serviço', 1000) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let proposal = query!(
        "INSERT INTO proposals (firm_id, opportunity_id, created_by, terms, issuance, status, sent_on, valid_until)
         VALUES ({foreign_id}, {opportunity}, {admin_id}, '', '', 'sent', '2027-04-01', '2027-05-03')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok(ForeignRecords {
        opportunity,
        template,
        minimum,
        proposal,
    })
}

async fn assert_foreign_parents_are_hidden(
    app: &Application,
    admin: &User,
    base: &str,
    proposal_id: i64,
    foreign: &ForeignRecords,
) {
    app.post(format!("/erp/crm/oportunidades/{}/propostas", foreign.opportunity))
        .acting_as(admin)
        .json(json!({"template_id": "invalid"}))
        .await
        .assert_status(404);
    app.patch(format!("{base}/{}", proposal_id + 1000))
        .acting_as(admin)
        .json(json!({"terms": "invalid"}))
        .await
        .assert_status(404);
    app.post(base)
        .acting_as(admin)
        .json(json!({"template_id": foreign.template, "pricing": "invalid"}))
        .await
        .assert_status(404);
    app.get(format!("{base}/{}/imprimir", foreign.proposal))
        .acting_as(admin)
        .await
        .assert_status(404);
    for url in [
        format!("{TEMPLATES}/{}", foreign.template),
        format!("{MINIMUMS}/{}", foreign.minimum),
    ] {
        app.patch(&url)
            .acting_as(admin)
            .json(json!({}))
            .await
            .assert_status(404);
        app.delete(&url).acting_as(admin).await.assert_status(404);
    }
}

async fn assert_malformed_payloads_still_answer_404(
    app: &Application,
    admin: &User,
    base: &str,
    href: &str,
    foreign_minimum: i64,
) {
    let malformed = json!({"minimum_id": foreign_minimum, "fee": "invalid"});
    app.post(base)
        .acting_as(admin)
        .json(json!({"pricing": malformed, "template_id": "invalid"}))
        .await
        .assert_status(404);
    app.post(format!("{base}/calculo"))
        .acting_as(admin)
        .json(json!({"terms": malformed}))
        .await
        .assert_status(404);
    app.patch(href)
        .acting_as(admin)
        .json(json!({"terms": malformed}))
        .await
        .assert_status(404);
}
