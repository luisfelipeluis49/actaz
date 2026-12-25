//! Approved work never leaves the invoicing screen in silence (#519): it is in the queue, or the screen says what it lacks.
use super::*;
use crate::common::members::member_with_permissions;
use std::collections::BTreeSet;

const LIST: &str = "/erp/financeiro/faturamento";

type Ids = BTreeSet<i64>;

/// Everything approved and billable that no invoice holds, straight from the tables.
async fn waiting(firm_id: i64) -> laravel::Result<(Ids, Ids)> {
    let time = query!(
        "SELECT id FROM time_entries WHERE firm_id={firm_id} AND status='aprovado' AND billable AND invoice_id IS NULL"
    )
    .select_as::<(i64,)>()
    .await?;
    let expenses = query!(
        "SELECT id FROM case_expenses WHERE firm_id={firm_id} AND status='registrada' AND reimbursable
           AND invoice_id IS NULL AND funding_state='adiantada_escritorio_pendente'"
    )
    .select_as::<(i64,)>()
    .await?;
    let ids = |rows: Vec<(i64,)>| rows.into_iter().map(|(id,)| id).collect();
    Ok((ids(time), ids(expenses)))
}

/// The case of a contact, with an hour, an expense with a receipt and one without.
async fn work(firm_id: i64, admin_id: i64, contact_id: Option<i64>) -> laravel::Result<(i64, [i64; 3])> {
    let case =
        create!(LegalCase::factory() { firm_id: firm_id, contact_id: contact_id, responsible_user_id: Some(admin_id) })
            .await?;
    let hour = approved_entry(firm_id, admin_id, case.id, 20_000).await?;
    let proven = reimbursable_expense(firm_id, admin_id, case.id, 5_000).await?;
    add_expense_receipt(firm_id, proven).await?;
    let unproven = reimbursable_expense(firm_id, admin_id, case.id, 7_000).await?;
    Ok((case.id, [hour, proven, unproven]))
}

async fn lead(firm_id: i64) -> laravel::Result<Contact> {
    create!(Contact::factory() { firm_id: firm_id, contact_type: "lead", name: "Ana Interessada" }).await
}

/// (kind, id, what is missing) of the blocked rows of one case.
fn missing_of(rows: &[invoicing::BlockedRow], case_id: i64) -> BTreeSet<(String, i64, String)> {
    rows.iter()
        .filter(|row| row.legal_case_id == case_id)
        .map(|row| (row.kind.clone(), row.id, row.missing.clone()))
        .collect()
}

fn lacks(kind: &str, id: i64, missing: &str) -> (String, i64, String) {
    (kind.to_owned(), id, missing.to_owned())
}

#[laravel::test]
async fn everything_billable_is_in_the_queue_or_says_what_it_lacks(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, _) = setup().await?;
    let (_, [_, _, unproven]) = work(firm.id, admin.id, Some(client.id)).await?;
    let (lead_case, of_lead) = work(firm.id, admin.id, Some(lead(firm.id).await?.id)).await?;
    let (lone_case, of_nobody) = work(firm.id, admin.id, None).await?;

    let queue = invoicing::queue(firm.id).await?;
    let expense_queue = invoicing::expense_queue(firm.id).await?;
    let blocked = invoicing::blocked(firm.id).await?;
    let ids_of = |kind: &str| -> Vec<i64> {
        let rows = blocked.iter().filter(|row| row.kind == kind);
        rows.map(|row| row.id).collect()
    };
    let mut time: Vec<i64> = queue.iter().map(|row| row.time_entry_id).collect();
    time.extend(ids_of("tempo"));
    let mut expenses: Vec<i64> = expense_queue.iter().map(|row| row.expense_id).collect();
    expenses.extend(ids_of("despesa"));

    let (all_time, all_expenses) = waiting(firm.id).await?;
    assert_eq!(time.iter().copied().collect::<Ids>(), all_time);
    assert_eq!(expenses.iter().copied().collect::<Ids>(), all_expenses);
    assert_eq!(
        (time.len(), expenses.len()),
        (all_time.len(), all_expenses.len()),
        "in one place only"
    );

    let of = |ids: [i64; 3], missing: &str| {
        BTreeSet::from([
            lacks("tempo", ids[0], missing),
            lacks("despesa", ids[1], missing),
            lacks("despesa", ids[2], missing),
        ])
    };
    assert_eq!(missing_of(&blocked, lead_case), of(of_lead, "contato_lead"));
    assert_eq!(missing_of(&blocked, lone_case), of(of_nobody, "sem_contato"));
    let row = blocked.iter().find(|row| row.id == unproven && row.kind == "despesa");
    assert_eq!(row.expect("expense of a client").missing, "sem_comprovante");
    Ok(())
}

#[laravel::test]
async fn a_lead_becomes_a_client_and_its_work_enters_the_queue(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let lead = lead(firm.id).await?;
    let (case_id, [hour, _, _]) = work(firm.id, admin.id, Some(lead.id)).await?;
    let page = app.get(LIST).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_eq!(page.prop("can_make_client").unwrap(), true);
    let blocked = page.prop("blocked").unwrap().as_array().unwrap().clone();
    let shown = blocked.iter().find(|row| row["id"] == hour && row["kind"] == "tempo");
    assert_eq!(shown.expect("the hour")["client_name"], "Ana Interessada");

    let address = format!("/erp/crm/contatos/{}/cliente", lead.id);
    for _ in 0..2 {
        app.post(&address).acting_as(&admin).await.assert_redirect();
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
async fn only_who_manages_contacts_of_the_firm_makes_a_client(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let lead = lead(firm.id).await?;
    work(firm.id, admin.id, Some(lead.id)).await?;
    let address = format!("/erp/crm/contatos/{}/cliente", lead.id);
    let keys = ["finance.view", "finance.manage", "law.cases.view", "crm.contacts.view"];
    let finance_only = member_with_permissions(&firm, &keys).await?;
    app.post(&address).acting_as(&finance_only).await.assert_status(403);
    let page = app
        .get(LIST)
        .acting_as(&finance_only)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(page.prop("can_make_client").unwrap(), false);

    let other = Firm::factory().create().await?;
    let outsider = member_with_permissions(&other, &["crm.contacts.manage", "crm.contacts.view"]).await?;
    app.post(&address).acting_as(&outsider).await.assert_status(404);

    query!("UPDATE contacts SET anonymized_at=now() WHERE id={lead.id}")
        .update()
        .await?;
    app.post(&address).acting_as(&admin).await.assert_status(404);
    let kind = query!("SELECT contact_type FROM contacts WHERE id={lead.id}")
        .scalar::<String>()
        .await?;
    assert_eq!(kind.as_deref(), Some("lead"));
    Ok(())
}

/// A sealed case that the reader may not open is counted and summed, without its client.
#[laravel::test]
async fn blocked_work_of_a_sealed_case_names_nobody(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    let lead = lead(firm.id).await?;
    let (case_id, _) = work(firm.id, admin.id, Some(lead.id)).await?;
    LegalCase::find_or_fail(case_id).await?.seal(admin.id).await?;
    let keys = ["finance.view", "finance.manage", "law.cases.view"];
    let reader = member_with_permissions(&firm, &keys).await?;

    let page = app.get(LIST).acting_as(&reader).await.assert_ok().assert_inertia();
    assert_eq!(
        page.prop("restricted_blocked").unwrap(),
        &json!({"count":3,"amount_cents":"32000"})
    );
    assert!(!page.prop("blocked").unwrap().to_string().contains("Ana Interessada"));

    // Without the right to bill, not even the sum is told.
    let viewer = member_with_permissions(&firm, &["finance.view"]).await?;
    let page = app.get(LIST).acting_as(&viewer).await.assert_ok().assert_inertia();
    assert!(page.prop("restricted_blocked").unwrap().is_null());
    assert_eq!(page.prop("blocked").unwrap(), &json!([]));
    Ok(())
}
