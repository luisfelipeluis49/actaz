use app::models::opportunity::Opportunity;
use app::models::proposal::Proposal;
use app::models::{Contact, Firm, User};
use app::seeders;
use laravel::db::query;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

const MINIMUMS: &str = "/erp/crm/propostas/tabela-seccional";
const TEMPLATES: &str = "/erp/crm/propostas/modelos";

async fn setup(app: &Application) -> laravel::Result<(Firm, User, User, User, Opportunity)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    query!("UPDATE firms SET public_site_identity = NULL WHERE id = {firm.id}")
        .update()
        .await?;
    let mut users = Vec::new();
    for prefix in ["admin", "colaborador", "supervisionado"] {
        users.push(
            User::query()
                .filter(User::email.eq(format!("{prefix}@gammarogoncalves.com.br")))
                .first_or_fail()
                .await?,
        );
    }
    let [admin, collaborator, supervised]: [User; 3] =
        users.try_into().unwrap_or_else(|_| unreachable!("three seeded users"));
    app.post("/erp/crm/contacts")
        .acting_as(&admin)
        .form([("name", "Pessoa de teste"), ("email", "proposal@example.test")])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::name.eq("Pessoa de teste"))
        .first_or_fail()
        .await?;
    let opportunity = Opportunity::query()
        .filter(Opportunity::firm_id.eq(firm.id) & Opportunity::contact_id.eq(contact.id))
        .first_or_fail()
        .await?;
    Ok((firm, admin, collaborator, supervised, opportunity))
}

fn base(opportunity_id: i64) -> String {
    format!("/erp/crm/oportunidades/{opportunity_id}/propostas")
}

fn terms() -> Value {
    json!({
        "fee": {"mode": "fixo", "fixed_cents": 100000},
        "object": "Elaboração de parecer",
        "scope": "specific",
        "instance": "Primeira instância",
        "payment": "Pagamento em duas parcelas",
        "expenses_included": false,
        "court_costs_included": false,
        "settlement": "Honorários preservados em caso de acordo.",
        "sucumbencia": "Pertence ao advogado, salvo acordo em contrário.",
        "adjustment_termination": "Verificar o trabalho realizado na rescisão.",
        "validity_days": 30,
        "service_uf": "SP",
    })
}

async fn oab(firm_id: i64, user_id: i64) -> laravel::Result<()> {
    query!(
        "INSERT INTO member_oab_registrations (firm_id, user_id, number, state, kind, active)
        VALUES ({firm_id}, {user_id}, '998881', 'SP', 'principal', true)"
    )
    .insert()
    .await?;
    Ok(())
}

async fn draft(app: &Application, admin: &User, opportunity: &Opportunity) -> laravel::Result<Proposal> {
    app.post(base(opportunity.id))
        .acting_as(admin)
        .json(json!({}))
        .await
        .assert_redirect();
    Proposal::query()
        .filter(Proposal::firm_id.eq(opportunity.firm_id) & Proposal::opportunity_id.eq(opportunity.id))
        .order_by(Proposal::id.desc())
        .first_or_fail()
        .await
}

#[laravel::test]
async fn ced_art_48_and_eoab_arts_22_to_24a_block_missing_terms_and_oab(app: Application) -> laravel::Result<()> {
    let (_, admin, _, _, opportunity) = setup(&app).await?;
    let proposal = draft(&app, &admin, &opportunity).await?;
    let href = format!("{}/{}", base(opportunity.id), proposal.id);
    let response = app.get(&href).acting_as(&admin).await;
    let view = response.assert_ok().assert_inertia();
    view.component("Erp/Crm/Proposals/Edit");
    let findings = view.prop("review.assessment.findings").unwrap().as_array().unwrap();
    for code in [
        "oab",
        "object",
        "scope",
        "payment",
        "expenses",
        "court_costs",
        "settlement",
        "adjustment_termination",
        "fee_mode",
    ] {
        assert!(
            findings.iter().any(|f| f["code"] == code && f["severity"] == "BLOCK"),
            "{code}"
        );
    }
    let digest = view.prop("digest").unwrap();
    app.post(format!("{href}/enviar"))
        .acting_as(&admin)
        .json(json!({"digest": digest, "confirmations": ["minimum_unverified"]}))
        .await
        .assert_status(422);
    app.assert_database_has("proposals", json!({"id": proposal.id, "status": "draft"}))
        .await;
    Ok(())
}

#[laravel::test]
async fn ced_art_48_and_cc_art_132_issue_snapshot_confirmations_acceptance_and_revision(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, collaborator, _, opportunity) = setup(&app).await?;
    app.travel_to("2027-04-01T15:00:00Z".parse::<Timestamp>()?);
    oab(firm.id, admin.id).await?;
    let proposal = draft(&app, &admin, &opportunity).await?;
    let href = format!("{}/{}", base(opportunity.id), proposal.id);
    let price = 120000_i64;
    let minimum = query!(
        "INSERT INTO seccional_fee_minimums (firm_id, uf, service, minimum_cents)
        VALUES ({firm.id}, 'SP', 'Parecer', {price}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let mut terms = terms();
    terms["minimum_id"] = json!(minimum);
    app.patch(&href)
        .acting_as(&admin)
        .json(json!({"terms": terms}))
        .await
        .assert_redirect_to(&href);
    let response = app.get(&href).acting_as(&admin).await;
    let view = response.assert_ok().assert_inertia();
    let digest = view.prop("digest").unwrap();
    let send = format!("{href}/enviar");
    app.post(&send)
        .acting_as(&admin)
        .json(json!({"digest": digest, "confirmations": []}))
        .await
        .assert_status(422);
    app.post(&send)
        .acting_as(&admin)
        .json(json!({"digest": digest, "confirmations": ["below_minimum"]}))
        .await
        .assert_redirect_to(&href);
    app.get(&href)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("proposal.status", "sent")
        .equals("proposal.valid_until", "2027-05-03");
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "user_id": admin.id,
        "action": "proposal.confirmed", "subject_id": proposal.id}),
    )
    .await;
    app.patch(&href)
        .acting_as(&admin)
        .json(json!({"terms": terms}))
        .await
        .assert_status(422);
    app.get(&href)
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/Proposals/Show")
        .equals("audit", Value::Null)
        .equals("can_manage", false);
    app.get(format!("{href}/imprimir"))
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/Proposals/Print")
        .equals("parties.oab", "OAB/SP 998881");

    app.travel_to("2027-05-03T22:00:00Z".parse::<Timestamp>()?);
    app.post(format!("{href}/aceitar"))
        .acting_as(&admin)
        .await
        .assert_redirect_to(&href);
    app.get(&href)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("proposal.status", "accepted")
        .equals("proposal.resolved_on", "2027-05-03");
    app.post(format!("{href}/revisar"))
        .acting_as(&admin)
        .await
        .assert_redirect();
    let revised = Proposal::query()
        .filter(Proposal::firm_id.eq(firm.id) & Proposal::series_id.eq(proposal.id))
        .first_or_fail()
        .await?;
    assert_eq!(revised.version, 2);
    assert_eq!(revised.status, "draft");
    assert!(revised.issuance.is_none());
    app.get(format!("{}/{}", base(opportunity.id), revised.id))
        .acting_as(&collaborator)
        .await
        .assert_status(404);
    app.post(format!("{href}/revisar"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn cc_arts_427_428_expire_after_last_local_day_and_log_once(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator, _, opportunity) = setup(&app).await?;
    oab(firm.id, admin.id).await?;
    app.travel_to("2027-04-01T15:00:00Z".parse::<Timestamp>()?);
    let proposal = draft(&app, &admin, &opportunity).await?;
    let href = format!("{}/{}", base(opportunity.id), proposal.id);
    app.patch(&href)
        .acting_as(&admin)
        .json(json!({"terms": terms()}))
        .await
        .assert_redirect();
    let response = app.get(&href).acting_as(&admin).await;
    let digest = response.assert_inertia().prop("digest").unwrap().clone();
    app.post(format!("{href}/enviar"))
        .acting_as(&admin)
        .json(json!({"digest": digest, "confirmations": ["minimum_unverified"]}))
        .await
        .assert_redirect();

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

#[laravel::test]
async fn eoab_art_1_gates_pricing_drafts_and_issuance_and_hides_cross_firm_before_validation(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, collaborator, supervised, opportunity) = setup(&app).await?;
    let base = base(opportunity.id);
    let proposal = draft(&app, &admin, &opportunity).await?;
    let href = format!("{base}/{}", proposal.id);
    for staff in [&collaborator, &supervised] {
        app.get(&base)
            .acting_as(staff)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("versions", 0);
        app.get(&href).acting_as(staff).await.assert_status(404);
        app.get(format!("{href}/imprimir"))
            .acting_as(staff)
            .await
            .assert_status(404);
        app.post(format!("{base}/calculo"))
            .acting_as(staff)
            .json(json!({}))
            .await
            .assert_status(403);
        app.post(&base)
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

    let foreign = Firm::factory().create().await?;
    let contact_id = query!(
        "INSERT INTO contacts (firm_id, name, contact_type, source, legal_basis, status)
        VALUES ({foreign.id}, 'Outro contato', 'lead', 'manual', 'lgpd_7_v', 'active') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let opportunity_id = query!(
        "INSERT INTO opportunities (firm_id, contact_id, stage_id, title)
        SELECT {foreign.id}, {contact_id}, id, 'Outra oportunidade' FROM funnel_stages
        WHERE firm_id = {foreign.id} AND position = 1 RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    app.post(format!("/erp/crm/oportunidades/{opportunity_id}/propostas"))
        .acting_as(&admin)
        .json(json!({"template_id": "invalid"}))
        .await
        .assert_status(404);
    app.patch(format!("{base}/{}", proposal.id + 1000))
        .acting_as(&admin)
        .json(json!({"terms": "invalid"}))
        .await
        .assert_status(404);
    let foreign_template = query!(
        "INSERT INTO proposal_templates (firm_id, name, defaults)
        VALUES ({foreign.id}, 'Outro modelo', '') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    app.patch(format!("{TEMPLATES}/{foreign_template}"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    app.post(&base)
        .acting_as(&admin)
        .json(json!({"template_id": foreign_template}))
        .await
        .assert_status(404);
    assert_ne!(firm.id, foreign.id);
    Ok(())
}

#[laravel::test]
async fn ced_arts_48_50_template_and_minimum_settings_use_a_copy_and_current_review(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _, opportunity) = setup(&app).await?;
    oab(firm.id, admin.id).await?;
    let base = base(opportunity.id);
    let template = json!({"name": "Parecer", "terms": terms()});
    app.post(TEMPLATES)
        .acting_as(&admin)
        .json(&template)
        .await
        .assert_redirect_to(TEMPLATES);
    let template_id = query!("SELECT id FROM proposal_templates WHERE firm_id = {firm.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.patch("/erp/crm/propostas/uf-padrao")
        .acting_as(&admin)
        .json(json!({"uf": "SP"}))
        .await
        .assert_redirect_to(MINIMUMS);
    app.post(MINIMUMS)
        .acting_as(&admin)
        .json(json!({"uf": "SP", "service": "Parecer", "minimum_cents": 200000}))
        .await
        .assert_redirect_to(MINIMUMS);
    let minimum = query!("SELECT id FROM seccional_fee_minimums WHERE firm_id = {firm.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let payload = json!({"fee": {"mode": "fixo", "fixed_cents": 100000}, "minimum_id": minimum});
    let calculation = app
        .post(format!("{base}/calculo"))
        .acting_as(&admin)
        .json(json!({"terms": payload}))
        .await;
    assert_eq!(calculation.assert_ok().json()["findings"][0]["code"], "below_minimum");
    app.post(&base)
        .acting_as(&admin)
        .json(json!({"template_id": template_id, "pricing": payload}))
        .await
        .assert_redirect();
    app.delete(format!("{TEMPLATES}/{template_id}"))
        .acting_as(&admin)
        .await
        .assert_redirect_to(TEMPLATES);
    let proposal = Proposal::query()
        .filter(Proposal::firm_id.eq(firm.id) & Proposal::opportunity_id.eq(opportunity.id))
        .first_or_fail()
        .await?;
    let href = format!("{base}/{}", proposal.id);
    let response = app.get(&href).acting_as(&admin).await;
    let view = response.assert_ok().assert_inertia();
    view.equals("terms.object", "Elaboração de parecer")
        .equals("terms.service_uf", "SP");
    let digest = view.prop("digest").unwrap();
    app.patch(format!("{MINIMUMS}/{minimum}"))
        .acting_as(&admin)
        .json(json!({"uf": "SP", "service": "Parecer", "minimum_cents": 210000}))
        .await
        .assert_redirect_to(MINIMUMS);
    app.post(format!("{href}/enviar"))
        .acting_as(&admin)
        .json(json!({"digest": digest, "confirmations": ["below_minimum"]}))
        .await
        .assert_status(422);

    let response = app.get(&href).acting_as(&admin).await;
    let digest = response.assert_ok().assert_inertia().prop("digest").unwrap().clone();
    app.post(format!("{href}/enviar"))
        .acting_as(&admin)
        .json(json!({"digest": digest, "confirmations": ["below_minimum"]}))
        .await
        .assert_redirect_to(&href);
    app.post(format!("{href}/recusar"))
        .acting_as(&admin)
        .await
        .assert_redirect_to(&href);
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "action": "proposal.rejected", "subject_id": proposal.id}),
    )
    .await;
    Ok(())
}
