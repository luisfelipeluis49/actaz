use app::models::User;
use app::models::proposal::Proposal;
use laravel::db::query;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

use super::{base, draft, oab, setup, terms};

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
