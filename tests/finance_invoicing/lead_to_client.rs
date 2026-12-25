//! "Tornar cliente" on the invoicing screen (#519) keeps the check for conflicts of interest of "Ganho" (ADR 0025).
use super::blocked::{LIST, lead, missing_of, work};
use super::*;
use crate::common::crm::user;
use crate::common::members::member_with_permissions;
use laravel::testing::TestResponse;

const NEW_DEAL: &str = "Nova oportunidade";

/// Opens a deal for the contact, as "Nova oportunidade" does.
async fn open_deal(firm_id: i64, contact_id: i64) -> laravel::Result<i64> {
    db::transaction(async |tx| {
        app::services::crm_funnel::lock_funnel(tx, firm_id).await?;
        let day = laravel::time::civil::date(2027, 1, 4);
        app::services::crm_funnel::create_initial_opportunity(tx, firm_id, contact_id, day, None, "outro").await
    })
    .await?;
    let id = query!("SELECT max(id) FROM opportunities WHERE firm_id={firm_id} AND contact_id={contact_id}");
    Ok(id.scalar::<i64>().await?.expect("opportunity"))
}

fn deal_path(id: i64, segment: &str) -> String {
    format!("/erp/crm/funil/oportunidades/{id}/{segment}")
}

/// Records who is on the other side of the deal and gives the answer of the check.
async fn oppose(app: &Application, actor: &User, deal: i64, name: &str) -> TestResponse {
    let party = json!({"party_name":name});
    let answer = app
        .post(deal_path(deal, "partes-contrarias"))
        .acting_as(actor)
        .json(party)
        .await;
    answer.assert_ok();
    answer
}

async fn make_client(app: &Application, actor: &User, contact_id: i64) -> TestResponse {
    app.post(format!("/erp/crm/contatos/{contact_id}/cliente"))
        .acting_as(actor)
        .json(json!({}))
        .await
}

async fn assert_refused(app: &Application, actor: &User, contact_id: i64, words: &str) -> laravel::Result<()> {
    let answer = make_client(app, actor, contact_id).await;
    answer.assert_invalid(&["contact"]);
    let errors = answer.json()["errors"]["contact"].to_string();
    assert!(errors.contains(words), "{errors}");
    assert_eq!(kind_of(contact_id).await?, "lead");
    assert_eq!(logged(contact_id, "contact.converted").await?, 0);
    Ok(())
}

async fn kind_of(contact_id: i64) -> laravel::Result<String> {
    let kind = query!("SELECT contact_type FROM contacts WHERE id={contact_id}");
    Ok(kind.scalar::<String>().await?.expect("contact"))
}

async fn logged(subject_id: i64, action: &str) -> laravel::Result<i64> {
    let count = query!("SELECT count(*) FROM activity_log WHERE action={action} AND subject_id={subject_id}");
    Ok(count.scalar::<i64>().await?.unwrap_or_default())
}

#[laravel::test]
async fn a_lead_becomes_a_client_and_its_work_enters_the_queue(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let lead = lead(firm.id).await?;
    let (case_id, [hour, _, _]) = work(firm.id, admin.id, Some(lead.id)).await?;
    let page = app.get(LIST).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_eq!(page.prop("can_make_client").unwrap(), true);
    open_deal(firm.id, lead.id).await?;
    let blocked = page.prop("blocked").unwrap().as_array().unwrap().clone();
    let shown = blocked.iter().find(|row| row["id"] == hour && row["kind"] == "tempo");
    assert_eq!(shown.expect("the hour")["client_name"], "Ana Interessada");

    for _ in 0..2 {
        make_client(&app, &admin, lead.id).await.assert_redirect();
    }
    let stored = query!("SELECT contact_type,status,legal_basis FROM contacts WHERE id={lead.id}")
        .select_one_as::<(String, String, Option<String>)>()
        .await?
        .expect("contact");
    // Not `converted`: reopening a deal in the funnel would make it a lead again.
    assert_eq!(stored, ("client".into(), "active".into(), Some("lgpd_7_v".into())));
    let logged = query!(
        "SELECT count(*) FROM activity_log WHERE firm_id={firm.id} AND action='contact.converted' AND subject_id={lead.id}"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(logged, Some(1), "the second press changes nothing");

    assert!(
        missing_of(&invoicing::blocked(firm.id).await?, case_id).len() == 1,
        "only the receipt"
    );
    invoicing::create_draft(firm.id, lead.id, &[hour], "2027-02-01", false, None, None, admin.id).await?;
    Ok(())
}

#[laravel::test]
async fn only_who_may_win_a_deal_of_the_firm_makes_a_client(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let lead = lead(firm.id).await?;
    work(firm.id, admin.id, Some(lead.id)).await?;
    open_deal(firm.id, lead.id).await?;
    let keys = ["finance.view", "finance.manage", "law.cases.view", "crm.contacts.view"];
    let finance_only = member_with_permissions(&firm, &keys).await?;
    // Edits contacts and moves deals, but "Ganho" is for a lawyer or an administrator.
    let collaborator = user("colaborador").await?;
    for key in ["finance.view", "crm.contacts.manage", "crm.funnel.manage"] {
        grant_finance_permission(firm.id, collaborator.id, key).await?;
    }
    for person in [&finance_only, &collaborator] {
        make_client(&app, person, lead.id).await.assert_status(403);
        let page = app.get(LIST).acting_as(person).await.assert_ok().assert_inertia();
        assert_eq!(page.prop("can_make_client").unwrap(), false);
    }
    assert_eq!(kind_of(lead.id).await?, "lead");

    let other = Firm::factory().create().await?;
    let outsider = member_with_permissions(&other, &["crm.contacts.manage", "crm.contacts.view"]).await?;
    make_client(&app, &outsider, lead.id).await.assert_status(404);

    query!("UPDATE contacts SET anonymized_at=now() WHERE id={lead.id}")
        .update()
        .await?;
    make_client(&app, &admin, lead.id).await.assert_status(404);
    let kind = query!("SELECT contact_type FROM contacts WHERE id={lead.id}")
        .scalar::<String>()
        .await?;
    assert_eq!(kind.as_deref(), Some("lead"));
    Ok(())
}

#[laravel::test]
async fn an_open_conflict_stops_the_conversion_until_it_is_cleared(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, _) = setup().await?;
    let lead = lead(firm.id).await?;
    // The second deal has nothing against it: one with a match is enough.
    let deal = open_deal(firm.id, lead.id).await?;
    open_deal(firm.id, lead.id).await?;
    let report = oppose(&app, &admin, deal, &client.name).await.json()["report"].clone();
    assert_eq!(report["unresolved"], true);

    assert_refused(&app, &admin, lead.id, "possível conflito de interesses").await?;
    // The refusal leaves its trace, as the one of "Ganho" does.
    assert_eq!(logged(deal, "opportunity.conflict_blocked").await?, 1);

    let clearance =
        json!({"snapshot":report["snapshot"],"justification":"Revisão ética concluída com justificativa registrada."});
    app.post(deal_path(deal, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(clearance)
        .await
        .assert_ok();
    make_client(&app, &admin, lead.id).await.assert_redirect();
    assert_eq!(kind_of(lead.id).await?, "client");
    Ok(())
}

/// The lead is the opposing party of somebody else's matter: its own deal names nobody.
#[laravel::test]
async fn a_lead_on_the_other_side_of_a_matter_is_stopped(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, _) = setup().await?;
    let lead = lead(firm.id).await?;
    open_deal(firm.id, lead.id).await?;
    let other = open_deal(firm.id, client.id).await?;
    oppose(&app, &admin, other, &lead.name).await;
    assert_refused(&app, &admin, lead.id, "possível conflito de interesses").await
}

/// What "Ganho" answers for the deal: the conversion has to say the same.
async fn refused_win(app: &Application, actor: &User, firm_id: i64, deal: i64) -> laravel::Result<String> {
    let won = query!("SELECT id FROM funnel_stages WHERE firm_id={firm_id} AND kind='won'");
    let stage = won.scalar::<i64>().await?.expect("won stage");
    let answer = app
        .patch(deal_path(deal, "etapa"))
        .acting_as(actor)
        .json(json!({"stage_id":stage}))
        .await;
    answer.assert_status(409);
    Ok(answer.json()["message"].as_str().expect("message").to_owned())
}

/// The firm has a registered case against the lead.
#[laravel::test]
async fn a_lead_on_the_other_side_of_a_case_is_stopped(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let lead = lead(firm.id).await?;
    let deal = open_deal(firm.id, lead.id).await?;
    let against = format!("{}, brasileira, casada", lead.name);
    create!(LegalCase::factory() { firm_id: firm.id, contact_id: None::<i64>, opposing_party: against }).await?;

    let message = refused_win(&app, &admin, firm.id, deal).await?;
    assert!(message.contains("possível conflito de interesses"), "{message}");
    assert_refused(&app, &admin, lead.id, &format!("{message} Abra a oportunidade")).await?;
    assert_eq!(logged(deal, "opportunity.conflict_blocked").await?, 2);
    Ok(())
}

/// Nobody knows whom the unread record names, and nothing on the deal can release it.
#[laravel::test]
async fn a_record_that_cannot_be_read_stops_the_conversion(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let lead = lead(firm.id).await?;
    let deal = open_deal(firm.id, lead.id).await?;
    let broken = create!(LegalCase::factory() { firm_id: firm.id, contact_id: None::<i64> }).await?;
    query!(
        "UPDATE legal_cases SET is_sealed=true, opposing_party=NULL, sealed_text='no ciphertext' WHERE id={broken.id}"
    )
    .update()
    .await?;

    let message = refused_win(&app, &admin, firm.id, deal).await?;
    assert!(message.contains("Avise o suporte"), "{message}");
    assert_refused(&app, &admin, lead.id, &message).await?;
    let answer = make_client(&app, &admin, lead.id).await.json()["errors"]["contact"].to_string();
    assert!(!answer.contains("Abra a oportunidade"), "{answer}");
    assert_eq!(logged(deal, "opportunity.conflict_blocked").await?, 3);

    query!("UPDATE legal_cases SET is_sealed=false, sealed_text=NULL WHERE id={broken.id}")
        .update()
        .await?;
    make_client(&app, &admin, lead.id).await.assert_redirect();
    assert_eq!(kind_of(lead.id).await?, "client");
    Ok(())
}

#[laravel::test]
async fn a_lead_without_an_open_deal_is_sent_to_open_one(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let lead = lead(firm.id).await?;
    assert_refused(&app, &admin, lead.id, NEW_DEAL).await?;
    // A lost deal cannot be cleared any more, so it does not count.
    let deal = open_deal(firm.id, lead.id).await?;
    let lost = query!("SELECT id FROM funnel_stages WHERE firm_id={firm.id} AND kind='lost'");
    let stage = lost.scalar::<i64>().await?.expect("lost stage");
    app.patch(deal_path(deal, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id":stage,"loss_reason":"outro"}))
        .await
        .assert_redirect();
    assert_refused(&app, &admin, lead.id, NEW_DEAL).await
}

fn with_screening_limit() -> Application {
    app::testing::configure()
        .with_env("CRM_CONFLICT_MAX_CANDIDATES", "1")
        .create()
}

#[laravel::test(app = with_screening_limit)]
async fn a_check_that_did_not_finish_stops_the_conversion(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let lead = lead(firm.id).await?;
    let deal = open_deal(firm.id, lead.id).await?;
    for name in ["Associação Orquídea", "Associação Bromélia"] {
        create!(Contact::factory() { firm_id: firm.id, contact_type: "client", name: name }).await?;
    }
    oppose(&app, &admin, deal, "Associação Orquídea").await;
    assert_refused(&app, &admin, lead.id, "Verificação de conflitos não concluída").await
}
