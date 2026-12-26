//! Approving an action (#393): the record belongs to the approver, exactly once, and every rule is checked again.

use super::super::grant_agent_use;
use super::{Desk, WEDNESDAY, approve, case_and_client, records, refusal, setup_firm_and_admin, valid_actions};
use crate::common::members::{LAWYER_EMAIL, add_member, member, member_with_permissions, seeded_user};
use crate::common::parse::{date, instant};
use app::models::contact_interaction::ContactInteraction;
use app::models::{ActivityLog, AgentProposal, Appointment, Contact, Firm, LegalCase, Task, User};
use app::services::agent_runtime::proposals::approve_proposal;
use laravel::db::query;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

/// Takes a permission away from the profile the user has in the firm.
async fn revoke(firm_id: i64, user: &User, key: &str) -> laravel::Result<()> {
    let revoked = query!(
        "DELETE FROM profile_permission
         WHERE profile_id = (SELECT profile_id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user.id})
           AND permission_id = (SELECT id FROM permissions WHERE key = {key})"
    )
    .delete()
    .await?;
    assert_eq!(revoked, 1, "the user had {key}");
    Ok(())
}

async fn assert_pending(proposal: &AgentProposal) -> laravel::Result<()> {
    let proposal = AgentProposal::find_or_fail(proposal.id).await?;
    assert_eq!(proposal.status, "pending", "{} was decided", proposal.kind);
    assert_eq!(proposal.executed_record_id, None);
    Ok(())
}

#[laravel::test]
async fn approving_creates_the_record_for_the_approver(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;
    let mut created = Vec::new();
    for (tool, arguments) in valid_actions(case.id, client.id) {
        let proposal = desk.propose(tool, arguments).await?;
        let (record_type, record_id) = approve(&admin, &proposal).await?;
        let decided = AgentProposal::find_or_fail(proposal.id).await?;
        assert_eq!(
            (decided.status.as_str(), decided.decided_by_id),
            ("approved", Some(admin.id))
        );
        assert_eq!(decided.executed_record_type.as_ref(), Some(&record_type));
        assert_eq!(decided.executed_record_id, Some(record_id));
        created.push((record_type, record_id));
    }
    let types: Vec<&str> = created.iter().map(|(record_type, _)| record_type.as_str()).collect();
    assert_eq!(types, ["appointment", "contact_interaction", "time_entry", "Task"]);
    assert_eq!(records(firm.id).await?, [1; 4]);

    assert_appointment(created[0].1, admin.id, &case, &client).await?;
    assert_interaction(created[1].1, admin.id, &client).await?;
    assert_time_entry(created[2].1, member(firm.id, admin.id).await?, &case).await?;
    assert_reminder(created[3].1, admin.id).await?;
    assert_logged(firm.id).await
}

async fn assert_appointment(id: i64, user_id: i64, case: &LegalCase, client: &Contact) -> laravel::Result<()> {
    let appointment = Appointment::find_or_fail(id).await?;
    assert_eq!(appointment.title, "Reunião com a cliente");
    let people = (appointment.responsible_user_id, appointment.created_by_id);
    assert_eq!(people, (Some(user_id), Some(user_id)));
    // 14:00 to 15:00 in São Paulo.
    assert_eq!(appointment.starts_at, instant("2029-03-16T17:00:00Z"));
    assert_eq!(appointment.ends_at, instant("2029-03-16T18:00:00Z"));
    assert_eq!(
        (appointment.legal_case_id, appointment.area.as_str()),
        (Some(case.id), "law")
    );
    assert_eq!(appointment.location.as_deref(), Some("Sala 2"));
    // The contact's number and page only: erasing the contact leaves no name behind here.
    let notes = format!(
        "Levar a procuração\n\nContato nº {0} do CRM: /erp/crm/contacts/{0}",
        client.id
    );
    assert_eq!(appointment.notes, Some(notes));
    Ok(())
}

async fn assert_interaction(id: i64, user_id: i64, client: &Contact) -> laravel::Result<()> {
    let entry = ContactInteraction::find_or_fail(id).await?;
    assert_eq!((entry.contact_id, entry.author_user_id), (client.id, Some(user_id)));
    assert_eq!((entry.kind.as_str(), entry.direction.as_str()), ("ligacao", "saida"));
    assert_eq!(entry.occurred_at, instant(WEDNESDAY));
    assert_eq!(
        Some(crate::common::encrypted::text(&entry.summary)),
        Some("Confirmou o envio dos documentos")
    );
    Ok(())
}

async fn assert_time_entry(id: i64, membership_id: i64, case: &LegalCase) -> laravel::Result<()> {
    let rows = query!(
        "SELECT membership_id, legal_case_id, minutes, worked_on::text, status, description
         FROM time_entries WHERE id = {id}"
    )
    .select_as::<(i64, i64, i32, String, String, String)>()
    .await?;
    let (member, case_id, minutes, day, status, description) = rows.into_iter().next().expect("the entry");
    assert_eq!((member, case_id, minutes), (membership_id, case.id, 90));
    assert_eq!((day.as_str(), status.as_str()), ("2029-03-14", "rascunho"));
    assert_eq!(laravel::crypt::decrypt_string(&description)?, "Preparação da audiência");
    Ok(())
}

async fn assert_reminder(id: i64, user_id: i64) -> laravel::Result<()> {
    let task = Task::find_or_fail(id).await?;
    assert_eq!(
        (task.title.as_str(), task.area.as_str()),
        ("Ligar para a Marina", "law")
    );
    assert_eq!((task.legal_case_id, task.assignee_id), (None, Some(user_id)));
    assert_eq!(
        (task.due_on, task.priority.as_str()),
        (Some(date("2029-03-15")), "high")
    );
    Ok(())
}

/// The modules' own audit entries, and one per approval.
async fn assert_logged(firm_id: i64) -> laravel::Result<()> {
    for (action, times) in [
        ("appointment.created", 1),
        ("time_entry.created", 1),
        ("agent_proposal.approved", 4),
    ] {
        let logged = ActivityLog::query()
            .filter(ActivityLog::firm_id.eq(firm_id) & ActivityLog::action.eq(action))
            .count()
            .await?;
        assert_eq!(logged, times, "{action}");
    }
    Ok(())
}

#[laravel::test]
async fn approving_twice_creates_one_record(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;
    for (tool, arguments) in valid_actions(case.id, client.id) {
        let proposal = desk.propose(tool, arguments).await?;
        // A double click: both requests see a pending proposal, and the row lock lets one of them through.
        let (first, second) = tokio::join!(
            Box::pin(approve_proposal(&admin, firm.id, proposal.id)),
            Box::pin(approve_proposal(&admin, firm.id, proposal.id))
        );
        assert_ne!(
            first.is_ok(),
            second.is_ok(),
            "{tool}: exactly one approval goes through"
        );
        let refused = first.err().or(second.err()).expect("one refusal");
        assert_eq!(refused.status().as_u16(), 409, "{tool}");
        assert_eq!(
            refusal(&admin, firm.id, proposal.id).await,
            409,
            "{tool} replayed later"
        );
    }
    assert_eq!(records(firm.id).await?, [1; 4]);
    Ok(())
}

#[laravel::test]
async fn approval_is_refused_when_the_permission_is_gone(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, _, _) = setup_firm_and_admin().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    grant_agent_use(firm.id, &lawyer).await?;
    let (case, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &lawyer).await?;
    let mut proposals = Vec::new();
    for (tool, arguments) in valid_actions(case.id, client.id) {
        proposals.push(desk.propose(tool, arguments).await?);
    }

    for key in ["agenda.manage", "crm.contacts.manage", "timesheet.log"] {
        revoke(firm.id, &lawyer, key).await?;
    }
    for proposal in &proposals {
        assert_eq!(refusal(&lawyer, firm.id, proposal.id).await, 403, "{}", proposal.kind);
        assert_pending(proposal).await?;
    }
    assert_eq!(records(firm.id).await?, [0; 4]);

    // Without access to the assistant nothing may be decided at all.
    revoke(firm.id, &lawyer, "agentes.usar").await?;
    assert_eq!(refusal(&lawyer, firm.id, proposals[0].id).await, 403);
    Ok(())
}

#[laravel::test]
async fn only_the_owner_of_the_conversation_may_approve(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, admin_profile) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;
    let colleague = User::factory().create().await?;
    add_member(&firm, &colleague, admin_profile.id).await?;
    let other_firm = create!(Firm::factory() {}).await?;
    let neighbour = member_with_permissions(&other_firm, &["agentes.usar", "agenda.manage"]).await?;

    for (tool, arguments) in valid_actions(case.id, client.id) {
        let proposal = desk.propose(tool, arguments).await?;
        assert_eq!(refusal(&colleague, firm.id, proposal.id).await, 403, "{tool}");
        assert_eq!(refusal(&neighbour, other_firm.id, proposal.id).await, 404, "{tool}");
        assert_pending(&proposal).await?;
    }
    assert_eq!(records(firm.id).await?, [0; 4]);
    Ok(())
}

/// Between the proposal and the approval a case may be sealed, a contact erased and a day filled up.
#[laravel::test]
async fn what_changed_since_the_proposal_is_checked_again(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (mut case, mut client) = case_and_client(firm.id).await?;
    let desk = Desk::open(&firm, &admin).await?;
    let [appointment, interaction, hours, _] = valid_actions(case.id, client.id);
    let mut proposals = Vec::new();
    for (tool, arguments) in [appointment, interaction, hours] {
        proposals.push(desk.propose(tool, arguments).await?);
    }

    let full_day = json!({ "legal_case_id": case.id, "minutes": 1380, "description": "Mutirão" });
    let full_day = desk.propose("propose_time_entry", full_day).await?;
    approve(&admin, &full_day).await?;
    assert_eq!(
        refusal(&admin, firm.id, proposals[2].id).await,
        422,
        "90 more minutes pass 24 hours"
    );

    update!(client {
        anonymized_at: Some(laravel::now().timestamp())
    })
    .await?;
    for proposal in &proposals[..2] {
        assert_eq!(refusal(&admin, firm.id, proposal.id).await, 404, "{}", proposal.kind);
    }

    let text = case.text();
    case.write_text(text, true).await?;
    for proposal in [&proposals[0], &proposals[2]] {
        assert_eq!(refusal(&admin, firm.id, proposal.id).await, 422, "{}", proposal.kind);
    }
    assert_eq!(records(firm.id).await?, [0, 0, 1, 0]);
    Ok(())
}
