use super::*;
use crate::common::finance::{category, member_id};
use app::jobs::DeliverCollectionOutbox;
use app::services::{client_registration, contact_merge, finance_collection, payments};

fn simples_url(client_id: i64) -> String {
    format!("/erp/financeiro/faturamento/clientes/{client_id}/simples")
}

async fn contact_simples(contact_id: i64) -> laravel::Result<Option<bool>> {
    Ok(query!("SELECT is_simples_nacional FROM contacts WHERE id={contact_id}")
        .select_one_as::<(Option<bool>,)>()
        .await?
        .expect("contact")
        .0)
}

async fn stored_taxes(invoice_id: i64) -> laravel::Result<(i64, i64, i64, i64)> {
    Ok(
        query!("SELECT irrf_cents, csll_cents, iss_cents, net_cents FROM invoices WHERE id={invoice_id}")
            .select_one_as()
            .await?
            .expect("invoice"),
    )
}

/// Security, policy, cross-tenant, PF, anonymized, lead, unknown-field, and audit guards on PATCH .../simples.
#[laravel::test]
async fn patch_client_simples_enforces_security_policy_and_audit_guards(app: Application) -> laravel::Result<()> {
    let (firm, admin, pj_client, _) = setup().await?;
    query!("UPDATE contacts SET is_company=true WHERE id={pj_client.id}")
        .update()
        .await?;
    assert_foreign_and_permission_guards(&app, firm.id, &admin, pj_client.id).await?;
    assert_lead_and_pf_guards(&app, firm.id, &admin).await?;
    assert_anonymized_and_unknown_field_guards(&app, firm.id, &admin, pj_client.id).await?;
    assert_happy_path_and_audit_kind(&app, firm.id, &admin, pj_client.id).await
}

async fn assert_foreign_and_permission_guards(
    app: &Application,
    firm_id: i64,
    admin: &User,
    pj_client_id: i64,
) -> laravel::Result<()> {
    let other_firm = create!(Firm::factory() { name: "Outro Escritório", slug: "outro-escritorio-simples" }).await?;
    let foreign = create!(Contact::factory() {
        firm_id: other_firm.id,
        contact_type: "client",
        is_company: true,
        status: "active",
        name: "Cliente Estrangeiro",
    })
    .await?;
    app.patch(simples_url(foreign.id))
        .acting_as(admin)
        .json(json!({ "is_simples_nacional": true }))
        .await
        .assert_status(404);
    assert_eq!(contact_simples(foreign.id).await?, None);

    let collab = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    assert!(
        query!("SELECT 1 FROM firm_user WHERE firm_id={firm_id} AND user_id={collab.id} AND active=true")
            .scalar::<i32>()
            .await?
            .is_some()
    );
    app.patch(simples_url(pj_client_id))
        .acting_as(&collab)
        .json(json!({ "is_simples_nacional": true }))
        .await
        .assert_status(403);
    assert_eq!(contact_simples(pj_client_id).await?, None);
    Ok(())
}

async fn assert_lead_and_pf_guards(app: &Application, firm_id: i64, admin: &User) -> laravel::Result<()> {
    let lead = create!(Contact::factory() {
        firm_id,
        contact_type: "lead",
        is_company: true,
        status: "active",
        name: "Lead Simples",
    })
    .await?;
    app.patch(simples_url(lead.id))
        .acting_as(admin)
        .json(json!({ "is_simples_nacional": true }))
        .await
        .assert_status(404);
    assert_eq!(contact_simples(lead.id).await?, None);

    let pf = create!(Contact::factory() {
        firm_id,
        contact_type: "client",
        is_company: false,
        status: "active",
        name: "Cliente PF",
    })
    .await?;
    app.patch(simples_url(pf.id))
        .acting_as(admin)
        .json(json!({ "is_simples_nacional": true }))
        .await
        .assert_status(422);
    assert_eq!(contact_simples(pf.id).await?, None);
    Ok(())
}

async fn assert_anonymized_and_unknown_field_guards(
    app: &Application,
    firm_id: i64,
    admin: &User,
    pj_client_id: i64,
) -> laravel::Result<()> {
    let anon = create!(Contact::factory() {
        firm_id,
        contact_type: "client",
        is_company: true,
        status: "active",
        name: "Cliente Anonimizado",
    })
    .await?;
    query!("UPDATE contacts SET anonymized_at=now() WHERE id={anon.id}")
        .update()
        .await?;
    app.patch(simples_url(anon.id))
        .acting_as(admin)
        .json(json!({ "is_simples_nacional": true }))
        .await
        .assert_status(404);
    assert_eq!(contact_simples(anon.id).await?, None);

    let bad = app
        .patch(simples_url(pj_client_id))
        .acting_as(admin)
        .json(json!({ "is_simples_nacional": true, "extra": 1 }))
        .await;
    assert!(matches!(bad.status().as_u16(), 400 | 422), "status={}", bad.status());
    assert_eq!(contact_simples(pj_client_id).await?, None);
    Ok(())
}

async fn assert_happy_path_and_audit_kind(
    app: &Application,
    firm_id: i64,
    admin: &User,
    pj_client_id: i64,
) -> laravel::Result<()> {
    app.patch(simples_url(pj_client_id))
        .acting_as(admin)
        .json(json!({ "is_simples_nacional": true }))
        .await
        .assert_redirect();
    assert_eq!(contact_simples(pj_client_id).await?, Some(true));
    let meta = query!(
        "SELECT metadata FROM activity_log
         WHERE firm_id={firm_id} AND action='finance.invoice.client_classified' AND subject_id={pj_client_id}
         ORDER BY id DESC LIMIT 1"
    )
    .scalar::<Value>()
    .await?;
    assert_eq!(meta, Some(json!({ "kind": "simples_nacional" })));
    Ok(())
}

/// `store_draft` rolls back atomically if Simples update fails on a PF client, and PJ->PF reclassification clears Simples.
#[laravel::test]
async fn store_draft_is_atomic_and_reclassifying_to_pf_clears_simples(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 100_000).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(json!({
            "client_id": client.id,
            "time_entry_ids": [entry],
            "competence_month": "2027-06-01",
            "public_body_payer": false,
            "client_is_simples_nacional": true,
        }))
        .await
        .assert_status(422);
    let drafts =
        query!("SELECT count(*)::bigint FROM invoices WHERE firm_id={firm.id} AND client_contact_id={client.id}")
            .scalar::<i64>()
            .await?;
    assert_eq!(drafts, Some(0));
    assert_eq!(contact_simples(client.id).await?, None);

    query!("UPDATE contacts SET is_company=true, is_simples_nacional=true WHERE id={client.id}")
        .update()
        .await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(json!({
            "client_id": client.id,
            "time_entry_ids": [entry],
            "competence_month": "2027-06-01",
            "public_body_payer": false,
            "client_is_company": false,
        }))
        .await
        .assert_redirect();
    assert_eq!(contact_simples(client.id).await?, None);
    Ok(())
}

/// The invoice changes a field of the client's form, so a form opened before it must not save the old value back.
#[laravel::test]
async fn an_invoice_that_changes_the_kind_makes_an_open_client_form_old(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 100_000).await?;
    query!("UPDATE contacts SET is_company=true, is_simples_nacional=true WHERE id={client.id}")
        .update()
        .await?;
    let opened = client_registration::revision(firm.id, client.id).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(json!({
            "client_id": client.id,
            "time_entry_ids": [entry],
            "competence_month": "2027-06-01",
            "public_body_payer": false,
            "client_is_company": false,
        }))
        .await
        .assert_redirect();
    assert!(!Contact::find_or_fail(client.id).await?.is_company);
    let refused = client_registration::ensure_current(firm.id, client.id, Some(&opened)).await;
    assert!(refused.is_err());
    Ok(())
}

/// Merging a PJ Simples contact into a PF target must never copy `is_simples_nacional` onto the PF target.
#[laravel::test]
async fn contact_merge_into_pf_never_inherits_simples_nacional(_: Application) -> laravel::Result<()> {
    let (firm, admin, pf_target, _) = setup().await?;
    let pj_source = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        is_company: true,
        status: "active",
        name: "Origem PJ Simples",
    })
    .await?;
    query!("UPDATE contacts SET is_simples_nacional=true WHERE id={pj_source.id}")
        .update()
        .await?;
    contact_merge::merge(&admin, firm.id, pj_source.id, pf_target.id).await?;
    assert_eq!(contact_simples(pf_target.id).await?, None);
    Ok(())
}

/// Edge-case thresholds around R$ 10.00 waivers and public-body payers with `is_simples_nacional = None`.
#[laravel::test]
async fn simples_blocking_thresholds_and_public_body_exemption(app: Application) -> laravel::Result<()> {
    app.travel_to("2027-06-05T15:00:00Z".parse::<Timestamp>()?);
    let (firm, admin, client, case) = setup().await?;
    let cat = category(firm.id, "honorarios_contratuais").await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido', iss_withheld=false WHERE id={firm.id}")
        .update()
        .await?;
    query!("UPDATE contacts SET is_company=true, is_simples_nacional=NULL WHERE id={client.id}")
        .update()
        .await?;
    assert_700_blocks_then_zeroes_irrf(firm.id, admin.id, client.id, case.id, cat).await?;
    assert_666_67_and_public_body_do_not_block(firm.id, admin.id, client.id, case.id, cat).await
}

/// TODO(legal) of #519: until somebody decides whether art. 27 of IN RFB 2.356/2026 counts before the new rules start,
/// a client in Simples still gets the IRRF withheld, and the hint of the page says so.
#[laravel::test]
async fn a_client_in_simples_still_has_irrf_before_the_new_rules_start(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let cat = category(firm.id, "honorarios_contratuais").await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido', iss_withheld=false WHERE id={firm.id}")
        .update()
        .await?;
    query!("UPDATE contacts SET is_company=true, is_simples_nacional=true WHERE id={client.id}")
        .update()
        .await?;
    for (month, day, irrf) in [("2027-02-01", "2027-02-28", 15_000), ("2027-03-01", "2027-03-01", 0)] {
        let entry = approved_entry(firm.id, admin.id, case.id, 1_000_000).await?;
        let draft = invoicing::create_draft(firm.id, client.id, &[entry], month, false, None, None, admin.id).await?;
        invoicing::emit(firm.id, draft, cat, "2027-12-31", day, admin.id).await?;
        assert_eq!(stored_taxes(draft).await?, (irrf, 0, 0, 1_000_000 - irrf), "{day}");
    }
    Ok(())
}

async fn assert_700_blocks_then_zeroes_irrf(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
    cat: i64,
) -> laravel::Result<()> {
    let entry = approved_entry(firm_id, admin_id, case_id, 70_000).await?;
    let draft =
        invoicing::create_draft(firm_id, client_id, &[entry], "2027-06-01", false, None, None, admin_id).await?;
    let err = invoicing::emit(firm_id, draft, cat, "2027-06-30", "2027-06-05", admin_id)
        .await
        .expect_err("R$ 700 has IRRF R$ 10.50 > R$ 10 so unanswered Simples must block");
    assert_eq!(err.status(), 422);

    invoicing::set_client_simples_nacional(firm_id, client_id, true, admin_id).await?;
    invoicing::emit(firm_id, draft, cat, "2027-06-30", "2027-06-05", admin_id).await?;
    assert_eq!(stored_taxes(draft).await?, (0, 0, 0, 70_000));
    Ok(())
}

async fn assert_666_67_and_public_body_do_not_block(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
    cat: i64,
) -> laravel::Result<()> {
    query!("UPDATE contacts SET is_simples_nacional=NULL WHERE id={client_id}")
        .update()
        .await?;
    let e_waived = approved_entry(firm_id, admin_id, case_id, 66_667).await?;
    let d_waived = invoicing::create_draft(
        firm_id,
        client_id,
        &[e_waived],
        "2027-06-01",
        false,
        None,
        None,
        admin_id,
    )
    .await?;
    invoicing::emit(firm_id, d_waived, cat, "2027-06-30", "2027-06-05", admin_id).await?;
    assert_eq!(stored_taxes(d_waived).await?, (0, 0, 0, 66_667));

    let e_pub = approved_entry(firm_id, admin_id, case_id, 1_000_000).await?;
    let d_pub = invoicing::create_draft(firm_id, client_id, &[e_pub], "2027-06-01", true, None, None, admin_id).await?;
    // A public body is asked for its government, never for its Simples (#479).
    let err = invoicing::emit(firm_id, d_pub, cat, "2027-06-30", "2027-06-05", admin_id)
        .await
        .expect_err("which government");
    assert!(format!("{err:?}").contains("de qual governo ele é"));
    super::contributions::mark_client_as_union_public_body(firm_id, admin_id, client_id).await?;
    invoicing::emit(firm_id, d_pub, cat, "2027-06-30", "2027-06-05", admin_id).await?;
    assert_eq!(stored_taxes(d_pub).await?, (48_000, 10_000, 0, 942_000));
    Ok(())
}

/// Pre-`tax_start` invoices include the "não calculada" note in both `mail_outbox.text_body` (before signature)
/// and `finance_charges.generic_description`.
#[laravel::test]
async fn early_invoice_marks_mail_outbox_and_charge_description(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let member = member_id(firm.id, admin.id).await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido', phone='(11) 3000-0000' WHERE id={firm.id}")
        .update()
        .await?;
    query!(
        "UPDATE contacts SET is_company=true, is_simples_nacional=false, email='c@example.com' WHERE id={client.id}"
    )
    .update()
    .await?;
    finance_collection::set_auto_send(firm.id, true, admin.id).await?;
    let cat = category(firm.id, "honorarios_contratuais").await?;
    let (_, number) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        cat,
        "2027-02-01",
        "2027-02-10",
        1_000_000,
    )
    .await?;
    let title_id = title_id_for_number(firm.id, &number).await?;
    assert_mail_outbox_note_before_signature(&app, firm.id, title_id).await?;
    assert_charge_description_includes_note(firm.id, admin.id, member, client.id, title_id).await
}

async fn assert_mail_outbox_note_before_signature(
    app: &Application,
    firm_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    // 2028-01-03 is a Monday at 12:00 America/Sao_Paulo (within send window and < 48h after due date 2027-12-31).
    app.travel_to("2028-01-03T15:00:00Z".parse::<Timestamp>()?);
    app.job(SweepCollectionReminders).await.assert_succeeded();
    app.job(DeliverCollectionOutbox::default()).await.assert_succeeded();
    let (outbox_body, mail_body_enc) = query!(
        "SELECT o.body, m.body_encrypted
         FROM collection_outbox o
         JOIN mail_outbox m ON m.id = o.mail_outbox_id
         WHERE o.firm_id={firm_id} AND o.title_id={title_id} LIMIT 1"
    )
    .select_one_as::<(String, Encrypted<String>)>()
    .await?
    .expect("delivered email outbox row");
    let mail_body = mail_body_enc.as_str();
    let note = "Observação: a retenção de PIS, COFINS e CSLL não está calculada na fatura.";
    let note_pos = mail_body.find(note).expect("mail_outbox must contain note");
    let sig_pos = mail_body
        .find("(11) 3000-0000")
        .expect("mail_outbox must contain firm signature");
    assert!(note_pos < sig_pos, "note must precede signature: {mail_body}");
    assert_eq!(outbox_body, mail_body);
    Ok(())
}

async fn assert_charge_description_includes_note(
    firm_id: i64,
    admin_id: i64,
    member: i64,
    client_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    let account_id = bank_account(firm_id, admin_id).await?;
    payments::save_payer_document(firm_id, client_id, "cnpj", "99999999000191", member, admin_id).await?;
    let _ = payments::create_connection(
        firm_id,
        "asaas",
        "sandbox",
        payments::Credentials {
            api_key: "test-only-key-not-a-real-secret".into(),
            environment: "sandbox".into(),
        },
        account_id,
        member,
        admin_id,
    )
    .await?;
    let fake = payments::FakeProvider::default();
    let charge_id = payments::create_charge(firm_id, title_id, "pix", None, "2027-12-31", &fake, admin_id).await?;
    let desc = query!("SELECT generic_description FROM finance_charges WHERE firm_id={firm_id} AND id={charge_id}")
        .scalar::<String>()
        .await?
        .expect("charge");
    assert!(desc.contains("Retenção de PIS/COFINS/CSLL não calculada"), "{desc}");
    Ok(())
}
