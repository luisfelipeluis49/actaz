use app::models::User;
use app::models::opportunity::Opportunity;
use app::models::proposal::Proposal;
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::Value;

use super::{MINIMUMS, TEMPLATES, base, draft, oab, setup, terms};

#[laravel::test]
async fn ced_arts_48_50_template_and_minimum_settings_use_a_copy_and_current_review(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _, opportunity) = setup(&app).await?;
    oab(firm.id, admin.id).await?;
    let base = base(opportunity.id);
    let (template_id, minimum) = seed_template_and_minimum(&app, &admin, firm.id).await?;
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
    assert_stale_review_is_refused(&app, &admin, &href, minimum).await;
    send_current_review(&app, &admin, &href).await;
    assert_issued_copy_ignores_template_edits(&app, &admin, &href, template_id).await;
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

async fn seed_template_and_minimum(app: &Application, admin: &User, firm_id: i64) -> laravel::Result<(i64, i64)> {
    let template = json!({"name": "Parecer", "terms": terms()});
    app.post(TEMPLATES)
        .acting_as(admin)
        .json(&template)
        .await
        .assert_redirect_to(TEMPLATES);
    let template_id = query!("SELECT id FROM proposal_templates WHERE firm_id = {firm_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.patch("/erp/crm/propostas/uf-padrao")
        .acting_as(admin)
        .json(json!({"uf": "SP"}))
        .await
        .assert_redirect_to(MINIMUMS);
    app.post(MINIMUMS)
        .acting_as(admin)
        .json(json!({"uf": "SP", "service": "Parecer", "minimum_cents": 200000}))
        .await
        .assert_redirect_to(MINIMUMS);
    let minimum = query!("SELECT id FROM seccional_fee_minimums WHERE firm_id = {firm_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok((template_id, minimum))
}

/// Editing the minimum after the review was loaded invalidates the digest it carried.
async fn assert_stale_review_is_refused(app: &Application, admin: &User, href: &str, minimum: i64) {
    let response = app.get(href).acting_as(admin).await;
    let view = response.assert_ok().assert_inertia();
    view.equals("terms.object", "Elaboração de parecer")
        .equals("terms.service_uf", "SP");
    let digest = view.prop("digest").unwrap();
    app.patch(format!("{MINIMUMS}/{minimum}"))
        .acting_as(admin)
        .json(json!({"uf": "SP", "service": "Parecer", "minimum_cents": 210000}))
        .await
        .assert_redirect_to(MINIMUMS);
    app.post(format!("{href}/enviar"))
        .acting_as(admin)
        .json(json!({"digest": digest, "confirmations": ["below_minimum"]}))
        .await
        .assert_status(422);
}

async fn send_current_review(app: &Application, admin: &User, href: &str) {
    let response = app.get(href).acting_as(admin).await;
    let digest = response.assert_ok().assert_inertia().prop("digest").unwrap().clone();
    app.post(format!("{href}/enviar"))
        .acting_as(admin)
        .json(json!({"digest": digest, "confirmations": ["below_minimum"]}))
        .await
        .assert_redirect_to(href);
}

async fn assert_issued_copy_ignores_template_edits(app: &Application, admin: &User, href: &str, template_id: i64) {
    let print_url = format!("{href}/imprimir");
    let before = app.get(&print_url).acting_as(admin).await;
    let before = before.assert_ok().assert_inertia();
    let mut edited_terms = terms();
    edited_terms["object"] = json!("Objeto alterado");
    edited_terms["fee"]["fixed_cents"] = json!(900000);
    app.patch(format!("{TEMPLATES}/{template_id}"))
        .acting_as(admin)
        .json(json!({"name": "Parecer alterado", "terms": edited_terms}))
        .await
        .assert_redirect_to(TEMPLATES);
    let after = app.get(&print_url).acting_as(admin).await;
    let after = after.assert_ok().assert_inertia();
    for prop in ["terms", "parties", "contractual_cents"] {
        assert_eq!(before.prop(prop), after.prop(prop), "{prop}");
    }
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
        let payload = success_fee_terms(bps, sucumbencia);
        store_issuance_terms(&app, &admin, firm.id, &opportunity, &proposal, (payload, block)).await?;
        assert_issuance_outcome(&app, &admin, &href, proposal.id, block).await;
    }
    Ok(())
}

fn success_fee_terms(bps: i64, sucumbencia: i64) -> Value {
    let mut payload = terms();
    payload["fee"] = json!({
        "mode": "exito", "percentage_bps": bps, "benefit_cents": 10_000_000,
        "sucumbencia_cents": sucumbencia, "success_in_money": true,
    });
    payload
}

async fn store_issuance_terms(
    app: &Application,
    admin: &User,
    firm_id: i64,
    opportunity: &Opportunity,
    proposal: &Proposal,
    (mut payload, block): (Value, Option<&str>),
) -> laravel::Result<()> {
    let href = format!("{}/{}", base(opportunity.id), proposal.id);
    if block == Some("client") {
        query!("UPDATE contacts SET name = '' WHERE firm_id = {firm_id} AND id = {opportunity.contact_id}")
            .update()
            .await?;
    }
    if block == Some("sucumbencia") {
        // The form itself rejects an empty clause. Exercise issuance against a stored incomplete draft.
        payload["sucumbencia"] = json!("");
        let stored_terms = laravel::crypt::encrypt(&payload)?;
        query!("UPDATE proposals SET terms = {stored_terms} WHERE firm_id = {firm_id} AND id = {proposal.id}")
            .update()
            .await?;
    } else {
        app.patch(&href)
            .acting_as(admin)
            .json(json!({"terms": payload}))
            .await
            .assert_redirect_to(&href);
    }
    Ok(())
}

async fn assert_issuance_outcome(app: &Application, admin: &User, href: &str, proposal_id: i64, block: Option<&str>) {
    let response = app.get(href).acting_as(admin).await;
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
        .acting_as(admin)
        .json(json!({"digest": digest, "confirmations": warnings}))
        .await;
    if block.is_some() {
        response.assert_status(422);
        app.assert_database_has("proposals", json!({"id": proposal_id, "status": "draft"}))
            .await;
    } else {
        response.assert_redirect_to(href);
        app.assert_database_has("proposals", json!({"id": proposal_id, "status": "sent"}))
            .await;
    }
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
    seed_old_key_proposals(firm.id, (pending.id, issued.id), &old_terms, &old_snapshot).await?;
    let before = serde_json::to_value(issued_row(firm.id, issued.id).await?)?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let issued_after = issued_row(firm.id, issued.id).await?;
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
    assert_issued_version_is_immutable(firm.id, issued.id, &old_terms).await;
    Ok(())
}

async fn assert_issued_version_is_immutable(firm_id: i64, issued_id: i64, old_terms: &str) {
    let err = query!("UPDATE proposals SET terms = {old_terms} WHERE firm_id = {firm_id} AND id = {issued_id}")
        .update()
        .await
        .unwrap_err();
    assert!(err.to_string().contains("issued proposal versions are immutable"));
}

async fn seed_old_key_proposals(
    firm_id: i64,
    (pending_id, issued_id): (i64, i64),
    old_terms: &str,
    old_snapshot: &str,
) -> laravel::Result<()> {
    query!("UPDATE proposals SET terms = {old_terms} WHERE firm_id = {firm_id} AND id IN ({pending_id}, {issued_id})")
        .update()
        .await?;
    query!(
        "UPDATE proposals SET issuance = {old_snapshot}, status = 'sent',
         sent_on = '2027-04-01', valid_until = '2027-05-03'
         WHERE firm_id = {firm_id} AND id = {issued_id}"
    )
    .update()
    .await?;
    query!("INSERT INTO proposal_templates (firm_id, name, defaults) VALUES ({firm_id}, 'Parecer', {old_terms})")
        .insert()
        .await?;
    Ok(())
}

async fn issued_row(firm_id: i64, issued_id: i64) -> laravel::Result<Proposal> {
    Ok(
        query!("SELECT * FROM proposals WHERE firm_id = {firm_id} AND id = {issued_id}")
            .select_as::<Proposal>()
            .await?
            .pop()
            .unwrap(),
    )
}
