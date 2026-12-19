use super::*;

mod steps;
use steps::*;

#[test]
fn withholding_uses_integer_rounding_and_the_month_threshold() {
    let calc = |gross, prior| {
        invoicing::calculate_withholding(gross, prior, 0, "sociedade", "lucro_presumido", true, 0, false)
    };
    let ten_thousand = calc(1_000_000, 0);
    assert_eq!((ten_thousand.irrf_cents, ten_thousand.csrf_cents), (15_000, 46_500));
    assert_eq!(1_000_000 - ten_thousand.irrf_cents - ten_thousand.csrf_cents, 938_500);
    let five_hundred = calc(50_000, 0);
    assert_eq!((five_hundred.irrf_cents, five_hundred.csrf_cents), (0, 2_325));
    assert_eq!(50_000 - five_hundred.irrf_cents - five_hundred.csrf_cents, 47_675);
    let two_hundred = calc(20_000, 0);
    assert_eq!((two_hundred.irrf_cents, two_hundred.csrf_cents), (0, 0));
    assert_eq!(20_000 - two_hundred.irrf_cents - two_hundred.csrf_cents, 20_000);
    let first_month_invoice = calc(15_000, 0);
    assert_eq!(
        (
            first_month_invoice.csrf_cumulative_cents,
            first_month_invoice.csrf_cents
        ),
        (698, 0)
    );
    let second_month_invoice =
        invoicing::calculate_withholding(15_000, 15_000, 0, "sociedade", "lucro_presumido", true, 0, false);
    assert_eq!(
        (
            second_month_invoice.csrf_cumulative_cents,
            second_month_invoice.csrf_cents
        ),
        (1_395, 1_395)
    );
    assert_withholding_exemptions();
}

fn assert_withholding_exemptions() {
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "simples_nacional", true, 500, false).iss_cents,
        0
    );
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "lucro_real", false, 500, false).irrf_cents,
        0
    );
    let autonomous = invoicing::calculate_withholding(1_000_000, 0, 0, "autonomo_pf", "lucro_real", true, 500, false);
    assert_eq!(
        (autonomous.irrf_cents, autonomous.csrf_cents, autonomous.iss_cents),
        (0, 0, 0)
    );
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "lucro_real", true, 500, true).iss_cents,
        0
    );
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "lucro_real", true, 500, false).iss_cents,
        50_000
    );
}

async fn make_company_presumido(firm_id: i64, client_id: i64) -> laravel::Result<()> {
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm_id} AND id={client_id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm_id}")
        .update()
        .await?;
    Ok(())
}

#[laravel::test]
async fn draft_reservation_deletion_emission_and_cancellation_preserve_the_invoice_number(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    make_company_presumido(firm.id, client.id).await?;
    let flow = Flow {
        firm_id: firm.id,
        admin_id: admin.id,
        client_id: client.id,
        case_id: case.id,
        entry: approved_entry(firm.id, admin.id, case.id, 1_000_000).await?,
    };
    let draft = assert_reservation_is_released_on_draft_deletion(&flow).await?;
    assert_time_items_can_be_added_and_removed(&flow, draft).await?;
    assert_manual_item_is_encrypted_and_removable(&flow, draft).await?;
    let (category, number) = emit_first_invoice(&flow, draft).await?;
    assert_invoice_listing_flags_free_text(&app, &admin, draft).await;
    assert_invoice_amounts_and_texts(&flow, draft).await?;
    assert_client_classification_and_ciphertext(&flow, draft).await?;
    assert_title_and_billing_state(&flow, &number).await?;
    assert_issued_invoice_is_immutable(&flow, draft).await?;
    let title_id = title_id_for_number(firm.id, &number).await?;
    assert_cancellation_exception_rejects_edits(&flow, draft, title_id).await;
    assert_cancellation_state_and_audit(&flow, draft).await?;
    assert_reissue_after_cancel(&flow, draft, category, &number).await
}

/// The cancellation exception releases time entries but must not let their minutes or rate change.
async fn assert_cancellation_exception_rejects_edits(flow: &Flow, draft: i64, title_id: i64) {
    assert_cancellation_exception_rejects(
        flow,
        draft,
        title_id,
        "UPDATE time_entries SET status='aprovado',invoice_id=NULL,minutes=minutes+1 WHERE firm_id=$1 AND id=$2",
        "the cancellation exception must not permit minute changes",
    )
    .await;
    assert_cancellation_exception_rejects(
        flow,
        draft,
        title_id,
        "UPDATE time_entries SET status='aprovado',invoice_id=NULL,rate_cents_snapshot=rate_cents_snapshot+1 WHERE firm_id=$1 AND id=$2",
        "the cancellation exception must not permit rate changes",
    )
    .await;
}

#[laravel::test]
async fn invoice_routes_accept_select_strings_and_blank_optional_text(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let first_entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let second_entry = approved_entry(firm.id, admin.id, case.id, 20_000).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(json!({"client_id":client.id,"time_entry_ids":[first_entry],"competence_month":"2027-05-01","free_text":""}))
        .await
        .assert_redirect();
    let draft = query!(
        "SELECT id FROM invoices WHERE firm_id={firm.id} AND client_contact_id={client.id} AND status='rascunho'"
    )
    .scalar::<i64>()
    .await?
    .expect("draft created through the UI route");
    assert_eq!(
        query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<Option<String>>()
            .await?
            .flatten(),
        None
    );
    add_second_time_entry_through_the_route(&app, &admin, firm.id, draft, second_entry).await?;
    emit_and_set_nsfe_through_the_routes(&app, &admin, firm.id, draft).await
}

async fn add_second_time_entry_through_the_route(
    app: &Application,
    admin: &User,
    firm_id: i64,
    draft: i64,
    second_entry: i64,
) -> laravel::Result<()> {
    app.post(format!("/erp/financeiro/faturamento/{draft}/itens/tempo"))
        .acting_as(admin)
        .json(json!({"time_entry_id":second_entry.to_string()}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT count(*)::bigint FROM invoice_items WHERE firm_id={firm_id} AND invoice_id={draft}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    Ok(())
}

async fn emit_and_set_nsfe_through_the_routes(
    app: &Application,
    admin: &User,
    firm_id: i64,
    draft: i64,
) -> laravel::Result<()> {
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.post(format!("/erp/financeiro/faturamento/{draft}/emissao"))
        .acting_as(admin)
        .json(json!({"category_id":category.to_string(),"issued_on":"2027-05-01","due_on":"2027-05-31"}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm_id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("emitida")
    );
    app.patch(format!("/erp/financeiro/faturamento/{draft}/nsfe"))
        .acting_as(admin)
        .json(json!({"nsfe_number":"NFS-45-UI","nsfe_issued_on":"2027-05-10"}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT nsfe_number,nsfe_issued_on::text FROM invoices WHERE firm_id={firm_id} AND id={draft}")
            .select_one_as::<(Option<String>, Option<String>)>()
            .await?
            .unwrap(),
        (Some("NFS-45-UI".to_owned()), Some("2027-05-10".to_owned()))
    );
    Ok(())
}
