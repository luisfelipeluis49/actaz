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
    let metadata = query!(
        "SELECT jsonb_agg(metadata)::text FROM activity_log WHERE firm_id = {firm.id} AND user_id = {admin.id}
         AND subject_id = {proposal.id} AND action IN ('proposal.confirmed', 'proposal.sent')"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    let metadata: Vec<Value> = serde_json::from_str(&metadata)?;
    assert_eq!(metadata.len(), 2);
    for entry in metadata {
        assert_eq!(
            entry,
            json!({
                "proposal_id": proposal.id, "opportunity_id": opportunity.id, "version": 1,
                "status": "sent", "warnings": ["below_minimum"],
            })
        );
    }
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

    let autonomous = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    app.travel_to("2027-05-03T22:00:00Z".parse::<Timestamp>()?);
    app.post(format!("{href}/aceitar"))
        .acting_as(&autonomous)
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
    app.post(&base)
        .acting_as(&admin)
        .json(json!({"template_id": foreign_template, "pricing": "invalid"}))
        .await
        .assert_status(404);
    let foreign_minimum = query!(
        "INSERT INTO seccional_fee_minimums (firm_id, uf, service, minimum_cents)
         VALUES ({foreign.id}, 'SP', 'Outro serviço', 1000) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let foreign_proposal = query!(
        "INSERT INTO proposals (firm_id, opportunity_id, created_by, terms, issuance, status, sent_on, valid_until)
         VALUES ({foreign.id}, {opportunity_id}, {admin.id}, '', '', 'sent', '2027-04-01', '2027-05-03')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    app.get(format!("{base}/{foreign_proposal}/imprimir"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    for url in [
        format!("{TEMPLATES}/{foreign_template}"),
        format!("{MINIMUMS}/{foreign_minimum}"),
    ] {
        app.patch(&url)
            .acting_as(&admin)
            .json(json!({}))
            .await
            .assert_status(404);
        app.delete(&url).acting_as(&admin).await.assert_status(404);
    }
    let malformed = json!({"minimum_id": foreign_minimum, "fee": "invalid"});
    app.post(&base)
        .acting_as(&admin)
        .json(json!({"pricing": malformed, "template_id": "invalid"}))
        .await
        .assert_status(404);
    app.post(format!("{base}/calculo"))
        .acting_as(&admin)
        .json(json!({"terms": malformed}))
        .await
        .assert_status(404);
    app.patch(&href)
        .acting_as(&admin)
        .json(json!({"terms": malformed}))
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
    let print_url = format!("{href}/imprimir");
    let before = app.get(&print_url).acting_as(&admin).await;
    let before = before.assert_ok().assert_inertia();
    let mut edited_terms = terms();
    edited_terms["object"] = json!("Objeto alterado");
    edited_terms["fee"]["fixed_cents"] = json!(900000);
    app.patch(format!("{TEMPLATES}/{template_id}"))
        .acting_as(&admin)
        .json(json!({"name": "Parecer alterado", "terms": edited_terms}))
        .await
        .assert_redirect_to(TEMPLATES);
    let after = app.get(&print_url).acting_as(&admin).await;
    let after = after.assert_ok().assert_inertia();
    for prop in ["terms", "parties", "contractual_cents"] {
        assert_eq!(before.prop(prop), after.prop(prop), "{prop}");
    }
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

#[laravel::test]
async fn proposal_validation_does_not_flash_fee_payloads(app: Application) -> laravel::Result<()> {
    let (_, admin, _, _, opportunity) = setup(&app).await?;
    let path = base(opportunity.id);
    app.post(&path)
        .acting_as(&admin)
        .form([
            ("template_id", "invalid"),
            ("pricing[fee][fixed_cents]", "12345"),
            ("terms[object]", "Private terms"),
        ])
        .from(&path)
        .await
        .assert_redirect_back_with_errors(&["template_id"])
        .assert_session_missing_input("terms")
        .assert_session_missing_input("pricing");
    Ok(())
}

#[laravel::test]
async fn issuance_applies_gemini_examples_and_requires_client_and_sucumbencia_clause(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _, opportunity) = setup(&app).await?;
    oab(firm.id, admin.id).await?;
    for (bps, sucumbencia, block) in [
        (3000, 1_000_000, None),
        (4500, 2_000_000, Some("quota_litis_limit")),
        (3000, 1_000_000, Some("sucumbencia")),
        (3000, 1_000_000, Some("client")),
    ] {
        let proposal = draft(&app, &admin, &opportunity).await?;
        let href = format!("{}/{}", base(opportunity.id), proposal.id);
        let mut payload = terms();
        payload["fee"] = json!({
            "mode": "exito", "percentage_bps": bps, "benefit_cents": 10_000_000,
            "sucumbencia_cents": sucumbencia, "success_in_money": true,
        });
        if block == Some("client") {
            query!("UPDATE contacts SET name = '' WHERE firm_id = {firm.id} AND id = {opportunity.contact_id}")
                .update()
                .await?;
        }
        if block == Some("sucumbencia") {
            // The form itself rejects an empty clause. Exercise issuance against a stored incomplete draft.
            payload["sucumbencia"] = json!("");
            let stored_terms = laravel::crypt::encrypt(&payload)?;
            query!("UPDATE proposals SET terms = {stored_terms} WHERE firm_id = {firm.id} AND id = {proposal.id}")
                .update()
                .await?;
        } else {
            app.patch(&href)
                .acting_as(&admin)
                .json(json!({"terms": payload}))
                .await
                .assert_redirect_to(&href);
        }
        let response = app.get(&href).acting_as(&admin).await;
        let view = response.assert_ok().assert_inertia();
        let findings = view.prop("review.assessment.findings").unwrap().as_array().unwrap();
        let blockers: Vec<_> = findings
            .iter()
            .filter(|f| f["severity"] == "BLOCK")
            .map(|f| f["code"].as_str().unwrap())
            .collect();
        assert_eq!(blockers, block.into_iter().collect::<Vec<_>>());
        let warnings: Vec<_> = findings
            .iter()
            .filter(|f| f["severity"] == "WARN")
            .map(|f| &f["code"])
            .collect();
        let digest = view.prop("digest").unwrap();
        let response = app
            .post(format!("{href}/enviar"))
            .acting_as(&admin)
            .json(json!({"digest": digest, "confirmations": warnings}))
            .await;
        if block.is_some() {
            response.assert_status(422);
            app.assert_database_has("proposals", json!({"id": proposal.id, "status": "draft"}))
                .await;
        } else {
            response.assert_redirect_to(&href);
            app.assert_database_has("proposals", json!({"id": proposal.id, "status": "sent"}))
                .await;
        }
    }
    Ok(())
}

const OLD_PROPOSAL_KEY: &str = "pppppppppppppppppppppppppppppppp";
const NEW_PROPOSAL_KEY: &str = "nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn";

fn proposal_rotation_app() -> Application {
    app::testing::configure()
        .with_env("APP_KEY", NEW_PROPOSAL_KEY)
        .with_env("APP_PREVIOUS_KEYS", OLD_PROPOSAL_KEY)
        .with_env("APP_CIPHER", "AES-256-CBC")
        .create()
}

#[laravel::test(app = proposal_rotation_app)]
async fn rotates_proposal_ciphertext_and_restores_issued_version_guard(app: Application) -> laravel::Result<()> {
    use laravel::crypt::{Cipher, Encrypter};

    let (firm, admin, _, _, opportunity) = setup(&app).await?;
    let pending = draft(&app, &admin, &opportunity).await?;
    let issued = draft(&app, &admin, &opportunity).await?;
    let previous = Encrypter::new(OLD_PROPOSAL_KEY, Cipher::Aes256Cbc)?;
    let terms = terms();
    let snapshot = json!({"review": {"assessment": {"contractual_cents": 100000}}});
    let old_terms = previous.encrypt(&terms)?;
    let old_snapshot = previous.encrypt(&snapshot)?;
    query!("UPDATE proposals SET terms = {old_terms} WHERE firm_id = {firm.id} AND id IN ({pending.id}, {issued.id})")
        .update()
        .await?;
    query!(
        "UPDATE proposals SET issuance = {old_snapshot}, status = 'sent',
         sent_on = '2027-04-01', valid_until = '2027-05-03'
         WHERE firm_id = {firm.id} AND id = {issued.id}"
    )
    .update()
    .await?;
    query!("INSERT INTO proposal_templates (firm_id, name, defaults) VALUES ({firm.id}, 'Parecer', {old_terms})")
        .insert()
        .await?;
    let issued_row =
        || query!("SELECT * FROM proposals WHERE firm_id = {firm.id} AND id = {issued.id}").select_as::<Proposal>();
    let before = serde_json::to_value(issued_row().await?.pop().unwrap())?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let issued_after = issued_row().await?.pop().unwrap();
    assert_eq!(serde_json::to_value(&issued_after)?, before);

    // Decrypt using a keyring with only the new key.
    let current = Encrypter::new(NEW_PROPOSAL_KEY, Cipher::Aes256Cbc)?;
    let pending_terms = query!("SELECT terms FROM proposals WHERE firm_id = {firm.id} AND id = {pending.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let defaults = query!("SELECT defaults FROM proposal_templates WHERE firm_id = {firm.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    for ciphertext in [&pending_terms, &issued_after.terms, &defaults] {
        assert_eq!(current.decrypt::<Value>(ciphertext)?, terms);
    }
    assert_eq!(
        current.decrypt::<Value>(issued_after.issuance.as_deref().unwrap())?,
        snapshot
    );
    let err = query!("UPDATE proposals SET terms = {old_terms} WHERE firm_id = {firm.id} AND id = {issued.id}")
        .update()
        .await
        .unwrap_err();
    assert!(err.to_string().contains("issued proposal versions are immutable"));
    Ok(())
}
