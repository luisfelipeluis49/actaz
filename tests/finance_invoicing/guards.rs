use super::*;

#[laravel::test]
async fn cancelled_invoice_tax_is_never_refunded_and_month_locks_serialize_same_payer(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm.id} AND id={client.id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_real' WHERE id={firm.id}")
        .update()
        .await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let (waived, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-03-01",
        "2027-03-01",
        15_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={waived}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    invoicing::cancel(firm.id, waived, "fatura dispensada", admin.id).await?;
    let (after_waiver, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-03-01",
        "2027-03-02",
        15_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={after_waiver}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let (withheld, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-03-01",
        "2027-03-03",
        50_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={withheld}")
            .scalar::<i64>()
            .await?,
        Some(3_023)
    );
    invoicing::cancel(firm.id, withheld, "fatura substituída", admin.id).await?;
    let (after_withholding, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-03-01",
        "2027-03-04",
        50_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={after_withholding}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let (different_month, _) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-04-01",
        "2027-04-01",
        15_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={different_month}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let other_client = create!(Contact::factory(){firm_id:firm.id,contact_type:"client",status:"active",name:"Outro cliente PJ",is_company:true}).await?;
    let other_case = create!(LegalCase::factory(){firm_id:firm.id,contact_id:Some(other_client.id),responsible_user_id:Some(admin.id)}).await?;
    let (different_client, _) = issue_invoice(
        firm.id,
        admin.id,
        other_client.id,
        other_case.id,
        category,
        "2027-03-01",
        "2027-03-05",
        50_000,
    )
    .await?;
    assert_eq!(
        query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id={different_client}")
            .scalar::<i64>()
            .await?,
        Some(2_325)
    );

    let concurrent_client = create!(Contact::factory(){firm_id:firm.id,contact_type:"client",status:"active",name:"Cliente concorrente PJ",is_company:true}).await?;
    let concurrent_case = create!(LegalCase::factory(){firm_id:firm.id,contact_id:Some(concurrent_client.id),responsible_user_id:Some(admin.id)}).await?;
    let first_entry = approved_entry(firm.id, admin.id, concurrent_case.id, 15_000).await?;
    let second_entry = approved_entry(firm.id, admin.id, concurrent_case.id, 15_000).await?;
    let first = invoicing::create_draft(
        firm.id,
        concurrent_client.id,
        &[first_entry],
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let second = invoicing::create_draft(
        firm.id,
        concurrent_client.id,
        &[second_entry],
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let (first_result, second_result) = tokio::join!(
        invoicing::emit(firm.id, first, category, "2027-05-31", "2027-05-01", admin.id),
        invoicing::emit(firm.id, second, category, "2027-05-31", "2027-05-01", admin.id)
    );
    first_result?;
    second_result?;
    let withheld = query!(
        "SELECT csrf_cents FROM invoices WHERE firm_id={firm.id} AND id IN ({first},{second}) ORDER BY csrf_cents"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|row| row.0)
    .collect::<Vec<_>>();
    assert_eq!(withheld, vec![0, 1_395]);
    Ok(())
}

#[laravel::test]
async fn numbering_is_per_firm_and_year_and_rollbacks_do_not_consume_a_number(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let (_, first_2028) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2028-01-01",
        "2028-01-02",
        10_000,
    )
    .await?;
    let (_, first_2027) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-01-01",
        "2027-01-02",
        10_000,
    )
    .await?;
    let (_, second_2027) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-02-01",
        "2027-02-02",
        10_000,
    )
    .await?;
    assert_eq!(
        (first_2028.as_str(), first_2027.as_str(), second_2027.as_str()),
        ("2028/000001", "2027/000001", "2027/000002")
    );

    let entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-03-01", false, None, None, admin.id).await?;
    query!("UPDATE firm_user SET active=false WHERE firm_id={firm.id} AND user_id={admin.id}")
        .update()
        .await?;
    assert!(
        invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id)
            .await
            .is_err()
    );
    query!("UPDATE firm_user SET active=true WHERE firm_id={firm.id} AND user_id={admin.id}")
        .update()
        .await?;
    assert_eq!(
        invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id).await?,
        "2027/000003"
    );

    let other_firm = Firm::factory().create().await?;
    query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active) SELECT {other_firm.id},{admin.id},id,true FROM profiles WHERE name='Administrator'").insert().await?;
    let other_category = match query!(
        "SELECT id FROM finance_categories WHERE firm_id={other_firm.id} AND code='honorarios_contratuais'"
    )
    .scalar::<i64>()
    .await?
    {
        Some(id) => id,
        None => {
            finance::create_category(
                other_firm.id,
                "honorarios_contratuais",
                "Honorários",
                "receita",
                admin.id,
            )
            .await?
        }
    };
    let other_client=create!(Contact::factory(){firm_id:other_firm.id,contact_type:"client",status:"active",name:"Cliente em outra firma"}).await?;
    let other_case=create!(LegalCase::factory(){firm_id:other_firm.id,contact_id:Some(other_client.id),responsible_user_id:Some(admin.id)}).await?;
    let (_, other_number) = issue_invoice(
        other_firm.id,
        admin.id,
        other_client.id,
        other_case.id,
        other_category,
        "2027-01-01",
        "2027-01-02",
        10_000,
    )
    .await?;
    assert_eq!(other_number, "2027/000001");
    Ok(())
}

#[laravel::test]
async fn database_guards_reject_ciphertext_edits_and_moving_issued_items(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 20_000).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-06-01", false, None, None, admin.id).await?;
    invoicing::emit(firm.id, draft, category, "2027-06-30", "2027-06-01", admin.id).await?;
    assert!(
        query!("UPDATE invoices SET service_description='plain text' WHERE firm_id={firm.id} AND id={draft}")
            .update()
            .await
            .is_err()
    );
    let item =
        query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND time_entry_id={entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let cipher = timesheets::encrypt_description("altered ciphertext")?;
    assert!(
        query!("UPDATE invoice_items SET description={cipher} WHERE firm_id={firm.id} AND id={item}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM invoice_items WHERE firm_id={firm.id} AND id={item}")
            .delete()
            .await
            .is_err(),
        "issued invoice items must reject deletes"
    );
    let target_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let target = invoicing::create_draft(
        firm.id,
        client.id,
        &[target_entry],
        "2027-06-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    assert!(
        query!("UPDATE invoice_items SET invoice_id={target} WHERE firm_id={firm.id} AND id={item}")
            .update()
            .await
            .is_err(),
        "the item guard must reject moving an issued item into a draft"
    );
    assert_eq!(
        query!("SELECT invoice_id FROM time_entries WHERE firm_id={firm.id} AND id={entry}")
            .scalar::<i64>()
            .await?,
        Some(draft)
    );
    Ok(())
}

#[laravel::test]
async fn competing_reservations_are_rejected_by_the_database_index(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 20_000).await?;
    let first =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-06-01", false, None, None, admin.id).await?;
    let other_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let second = invoicing::create_draft(
        firm.id,
        client.id,
        &[other_entry],
        "2027-06-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let description = timesheets::encrypt_description("Serviços advocatícios")?;
    let competing=db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_draft_release','on',true)").statement().await?;
        tx.query("UPDATE time_entries SET invoice_id=NULL WHERE firm_id=$1 AND id=$2 AND invoice_id=$3")
            .bind(firm.id).bind(entry).bind(first).update().await?;
        tx.query("INSERT INTO invoice_items(firm_id,invoice_id,kind,time_entry_id,description,quantity_minutes,amount_cents,reservation_active)
            VALUES($1,$2,'tempo',$3,$4,60,20000,true)")
            .bind(firm.id).bind(second).bind(entry).bind(description).insert().await?;
        Ok(())
    }).await;
    assert!(
        competing.is_err(),
        "the partial unique index must reject two active reservations for one time entry"
    );
    Ok(())
}
