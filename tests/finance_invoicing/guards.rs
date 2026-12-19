use super::*;

/// One payer and case in one firm, plus the revenue category invoices are emitted under.
#[derive(Clone, Copy)]
struct Scene {
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
    category: i64,
}

impl Scene {
    async fn new(firm: &Firm, admin: &User, client: &Contact, case: &LegalCase) -> laravel::Result<Self> {
        Ok(Self {
            firm_id: firm.id,
            admin_id: admin.id,
            client_id: client.id,
            case_id: case.id,
            category: honorarios_category(firm.id).await?,
        })
    }

    fn payer(self, client_id: i64, case_id: i64) -> Self {
        Self {
            client_id,
            case_id,
            ..self
        }
    }

    async fn issue(&self, month: &str, day: &str, amount_cents: i64) -> laravel::Result<(i64, String)> {
        issue_invoice(
            self.firm_id,
            self.admin_id,
            self.client_id,
            self.case_id,
            self.category,
            month,
            day,
            amount_cents,
        )
        .await
    }

    async fn issue_expecting_csrf(
        &self,
        month: &str,
        day: &str,
        amount_cents: i64,
        expected_csrf: i64,
    ) -> laravel::Result<i64> {
        let (invoice_id, _) = self.issue(month, day, amount_cents).await?;
        assert_eq!(csrf_cents(self.firm_id, invoice_id).await?, Some(expected_csrf));
        Ok(invoice_id)
    }

    async fn draft(&self, entry: i64, month: &str) -> laravel::Result<i64> {
        invoicing::create_draft(
            self.firm_id,
            self.client_id,
            &[entry],
            month,
            false,
            None,
            None,
            self.admin_id,
        )
        .await
    }

    async fn company_payer(&self, name: &str) -> laravel::Result<Self> {
        let firm_id = self.firm_id;
        let client = create!(Contact::factory(){firm_id:firm_id,contact_type:"client",status:"active",name:name,is_company:true}).await?;
        let case = create!(LegalCase::factory(){firm_id:firm_id,contact_id:Some(client.id),responsible_user_id:Some(self.admin_id)}).await?;
        Ok(self.payer(client.id, case.id))
    }
}

async fn honorarios_category(firm_id: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn csrf_cents(firm_id: i64, invoice_id: i64) -> laravel::Result<Option<i64>> {
    query!("SELECT csrf_cents FROM invoices WHERE firm_id={firm_id} AND id={invoice_id}")
        .scalar::<i64>()
        .await
}

async fn assert_same_payer_month_withholding(scene: &Scene) -> laravel::Result<()> {
    let waived = scene
        .issue_expecting_csrf("2027-03-01", "2027-03-01", 15_000, 0)
        .await?;
    invoicing::cancel(scene.firm_id, waived, "fatura dispensada", scene.admin_id).await?;
    scene
        .issue_expecting_csrf("2027-03-01", "2027-03-02", 15_000, 0)
        .await?;
    let withheld = scene
        .issue_expecting_csrf("2027-03-01", "2027-03-03", 50_000, 3_023)
        .await?;
    invoicing::cancel(scene.firm_id, withheld, "fatura substituída", scene.admin_id).await?;
    scene
        .issue_expecting_csrf("2027-03-01", "2027-03-04", 50_000, 0)
        .await?;
    Ok(())
}

async fn assert_other_month_and_payer_withholding(scene: &Scene) -> laravel::Result<()> {
    scene
        .issue_expecting_csrf("2027-04-01", "2027-04-01", 15_000, 0)
        .await?;
    let other = scene.company_payer("Outro cliente PJ").await?;
    other
        .issue_expecting_csrf("2027-03-01", "2027-03-05", 50_000, 2_325)
        .await?;
    Ok(())
}

async fn assert_concurrent_emits_serialize_same_payer(scene: &Scene) -> laravel::Result<()> {
    let concurrent = scene.company_payer("Cliente concorrente PJ").await?;
    let first_entry = approved_entry(scene.firm_id, scene.admin_id, concurrent.case_id, 15_000).await?;
    let second_entry = approved_entry(scene.firm_id, scene.admin_id, concurrent.case_id, 15_000).await?;
    let first = concurrent.draft(first_entry, "2027-05-01").await?;
    let second = concurrent.draft(second_entry, "2027-05-01").await?;
    let (firm_id, admin_id, category) = (scene.firm_id, scene.admin_id, scene.category);
    let (first_result, second_result) = tokio::join!(
        invoicing::emit(firm_id, first, category, "2027-05-31", "2027-05-01", admin_id),
        invoicing::emit(firm_id, second, category, "2027-05-31", "2027-05-01", admin_id)
    );
    first_result?;
    second_result?;
    let withheld = query!(
        "SELECT csrf_cents FROM invoices WHERE firm_id={firm_id} AND id IN ({first},{second}) ORDER BY csrf_cents"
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
    let scene = Scene::new(&firm, &admin, &client, &case).await?;
    assert_same_payer_month_withholding(&scene).await?;
    assert_other_month_and_payer_withholding(&scene).await?;
    assert_concurrent_emits_serialize_same_payer(&scene).await
}

async fn assert_numbers_restart_per_year(scene: &Scene) -> laravel::Result<()> {
    let (_, first_2028) = scene.issue("2028-01-01", "2028-01-02", 10_000).await?;
    let (_, first_2027) = scene.issue("2027-01-01", "2027-01-02", 10_000).await?;
    let (_, second_2027) = scene.issue("2027-02-01", "2027-02-02", 10_000).await?;
    assert_eq!(
        (first_2028.as_str(), first_2027.as_str(), second_2027.as_str()),
        ("2028/000001", "2027/000001", "2027/000002")
    );
    Ok(())
}

async fn assert_failed_emit_keeps_the_number(scene: &Scene) -> laravel::Result<()> {
    let (firm_id, admin_id, category) = (scene.firm_id, scene.admin_id, scene.category);
    let entry = approved_entry(firm_id, admin_id, scene.case_id, 10_000).await?;
    let draft = scene.draft(entry, "2027-03-01").await?;
    query!("UPDATE firm_user SET active=false WHERE firm_id={firm_id} AND user_id={admin_id}")
        .update()
        .await?;
    assert!(
        invoicing::emit(firm_id, draft, category, "2027-03-31", "2027-03-01", admin_id)
            .await
            .is_err()
    );
    query!("UPDATE firm_user SET active=true WHERE firm_id={firm_id} AND user_id={admin_id}")
        .update()
        .await?;
    assert_eq!(
        invoicing::emit(firm_id, draft, category, "2027-03-31", "2027-03-01", admin_id).await?,
        "2027/000003"
    );
    Ok(())
}

async fn other_firm_category(other_firm_id: i64, admin_id: i64) -> laravel::Result<i64> {
    let existing =
        query!("SELECT id FROM finance_categories WHERE firm_id={other_firm_id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?;
    match existing {
        Some(id) => Ok(id),
        None => {
            finance::create_category(
                other_firm_id,
                "honorarios_contratuais",
                "Honorários",
                "receita",
                admin_id,
            )
            .await
        }
    }
}

async fn assert_other_firm_numbers_independently(admin: &User) -> laravel::Result<()> {
    let other_firm = Firm::factory().create().await?;
    query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active) SELECT {other_firm.id},{admin.id},id,true FROM profiles WHERE name='Administrator'").insert().await?;
    let other_category = other_firm_category(other_firm.id, admin.id).await?;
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
async fn numbering_is_per_firm_and_year_and_rollbacks_do_not_consume_a_number(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let scene = Scene::new(&firm, &admin, &client, &case).await?;
    assert_numbers_restart_per_year(&scene).await?;
    assert_failed_emit_keeps_the_number(&scene).await?;
    assert_other_firm_numbers_independently(&admin).await
}

async fn assert_ciphertext_edits_and_deletes_rejected(firm_id: i64, draft: i64, entry: i64) -> laravel::Result<i64> {
    assert!(
        query!("UPDATE invoices SET service_description='plain text' WHERE firm_id={firm_id} AND id={draft}")
            .update()
            .await
            .is_err()
    );
    let item =
        query!("SELECT id FROM invoice_items WHERE firm_id={firm_id} AND invoice_id={draft} AND time_entry_id={entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let cipher = timesheets::encrypt_description("altered ciphertext")?;
    assert!(
        query!("UPDATE invoice_items SET description={cipher} WHERE firm_id={firm_id} AND id={item}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM invoice_items WHERE firm_id={firm_id} AND id={item}")
            .delete()
            .await
            .is_err(),
        "issued invoice items must reject deletes"
    );
    Ok(item)
}

#[laravel::test]
async fn database_guards_reject_ciphertext_edits_and_moving_issued_items(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let scene = Scene::new(&firm, &admin, &client, &case).await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 20_000).await?;
    let draft = scene.draft(entry, "2027-06-01").await?;
    invoicing::emit(firm.id, draft, scene.category, "2027-06-30", "2027-06-01", admin.id).await?;
    let item = assert_ciphertext_edits_and_deletes_rejected(firm.id, draft, entry).await?;
    let target_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let target = scene.draft(target_entry, "2027-06-01").await?;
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
