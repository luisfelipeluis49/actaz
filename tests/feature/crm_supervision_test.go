package feature_test

import (
	"context"
	"fmt"
	"testing"
	"time"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/database/seeders"
	"github.com/luisfelipeluis49/actaz/services/crmfollowups"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestRejectsIneligibleSupervisors(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	ctx := d.env.client.Context()
	lawyerID := d.memberID(t, d.lawyer.ID)
	foreign := tests.FirmIn(t, d.env.client).Admin()
	collabID := d.memberID(t, d.env.collaborator.ID)
	_, _ = db.Exec(ctx, "UPDATE firm_user SET active = false WHERE firm_id = ? AND id = ?", d.env.firm.ID, lawyerID)
	rev, _ := db.SelectOne[int64](ctx, "SELECT revision FROM firm_user WHERE id = ?", d.assistantID)
	for _, supID := range []int64{d.assistantID, foreign.Membership.ID, collabID, lawyerID} {
		d.env.client.ActingAs(&d.env.admin).PatchJSON(fmt.Sprintf("/adm/users/%d", d.assistantID), map[string]any{
			"profile_id": d.profileID, "supervision_kind": "estagiario", "supervisor_membership_id": supID, "revision": rev,
		}).AssertUnprocessable()
	}
}

func TestSupervisorDeactivationClearsAssistantAndSupervisor(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	_, oppID := d.createOpp(t)
	d.assign(t, oppID)
	_, _ = db.Exec(d.env.client.Context(), "UPDATE firm_user SET active = false WHERE firm_id = ? AND id = ?", d.env.firm.ID, d.supervisorID)
	assertSupervisionCleared(t, d.env.client, d.env.firm.ID, d.assistantID, oppID)
}

func TestSupervisorProfileChangeAndRemovalClearSupervision(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	ctx := d.env.client.Context()
	_, oppID := d.createOpp(t)
	d.assign(t, oppID)
	collabProfile, _ := db.SelectOne[int64](ctx, "SELECT id FROM profiles WHERE name = 'Collaborator'")
	_, _ = db.Exec(ctx, "UPDATE firm_user SET profile_id = ? WHERE firm_id = ? AND id = ?", collabProfile, d.env.firm.ID, d.supervisorID)
	assertSupervisionCleared(t, d.env.client, d.env.firm.ID, d.assistantID, oppID)
	lawyerProfile, _ := db.SelectOne[int64](ctx, "SELECT id FROM profiles WHERE name = 'AutonomousLawyer'")
	_, _ = db.Exec(ctx, "UPDATE firm_user SET profile_id = ? WHERE firm_id = ? AND id = ?", lawyerProfile, d.env.firm.ID, d.supervisorID)
	_, _ = db.Exec(ctx, "UPDATE opportunities SET responsible_member_id = ? WHERE firm_id = ? AND id = ?", d.supervisorID, d.env.firm.ID, oppID)
	_, _ = db.Exec(ctx, "UPDATE firm_user SET supervisor_membership_id = ? WHERE firm_id = ? AND id = ?", d.supervisorID, d.env.firm.ID, d.assistantID)
	d.assign(t, oppID)
	_, _ = db.Exec(ctx, "UPDATE firm_user SET removed_at = now(), active = false WHERE firm_id = ? AND id = ?", d.env.firm.ID, d.supervisorID)
	assertSupervisionCleared(t, d.env.client, d.env.firm.ID, d.assistantID, oppID)
}

func TestAssistantAssignmentIsScopedAndAuditedAndClearsOnReassignment(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	_, oppID := d.createOpp(t)
	adminID := d.memberID(t, d.env.admin.ID)
	foreign := tests.FirmIn(t, d.env.client).Admin()
	path := fmt.Sprintf("/erp/crm/oportunidades/%d/assistente", oppID)
	d.env.client.ActingAs(&d.lawyer).PutJSON(path, map[string]any{"assistant_membership_id": foreign.Membership.ID}).AssertNotFound()
	d.assign(t, oppID)
	assertLastActivity(t, d.env.client, d.env.firm.ID, "opportunity.assistant_set", oppID,
		fmt.Sprintf(`{"opportunity_id":%d,"assistant_membership_id":%d}`, oppID, d.assistantID))
	_, _ = db.Exec(d.env.client.Context(), "UPDATE opportunities SET responsible_member_id = ? WHERE firm_id = ? AND id = ?", adminID, d.env.firm.ID, oppID)
	d.env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": d.env.firm.ID, "id": oppID, "assistant_membership_id": nil})
	d.env.client.ActingAs(&d.env.admin).PutJSON(path, map[string]any{"assistant_membership_id": d.assistantID}).AssertUnprocessable()
	d.env.client.ActingAs(&d.env.admin).WithoutRedirects().PutJSON(path, map[string]any{"assistant_membership_id": nil}).AssertRedirectContains("/erp/crm/contacts/")
	assertLastActivity(t, d.env.client, d.env.firm.ID, "opportunity.assistant_set", oppID,
		fmt.Sprintf(`{"opportunity_id":%d,"assistant_membership_id":null}`, oppID))
}

func TestAssistantCanHandleAssignedMatterButCannotTakeReservedActions(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	cid, oppID := d.createOpp(t)
	detail := fmt.Sprintf("/erp/crm/contacts/%d", cid)
	triage := fmt.Sprintf("/erp/crm/oportunidades/%d/triagem", oppID)
	data := map[string]any{"subject": "Triagem atualizada", "description": "Descrição de teste"}
	tests.AssertInertia(t, tests.Visit(d.env.client.ActingAs(&d.assistant)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"subject": nil})
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PatchJSON(triage, data))
	d.assign(t, oppID)
	tests.AssertInertia(t, tests.Visit(d.env.client.ActingAs(&d.assistant)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"subject": "Assunto restrito"})
	d.env.client.ActingAs(&d.assistant).WithoutRedirects().PatchJSON(triage, data).AssertRedirectContains(detail)
	tests.AssertInertia(t, tests.Visit(d.env.client.ActingAs(&d.assistant)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"subject": "Triagem atualizada"})
	d.env.client.ActingAs(&d.assistant).WithoutRedirects().PostJSON(detail+"/interactions", map[string]any{"opportunity_id": oppID, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Interação supervisionada"}).AssertRedirectContains(detail)
	fuID, _ := db.SelectOne[int64](d.env.client.Context(), "SELECT id FROM follow_ups WHERE firm_id = ? AND opportunity_id = ? AND sequence = 1", d.env.firm.ID, oppID)
	d.env.client.ActingAs(&d.assistant).WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/follow-ups/%d/completion", fuID), map[string]any{}).AssertRedirectContains(detail)
	assertAssistantMovedAndBlockedStages(t, d, oppID)
	assertAssistantReservedPostsForbidden(t, d, cid, oppID)
}

func TestSupervisedMemberWhoIsNotTheAssistantGetsNoLegalAccess(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	cid, oppID := d.createOpp(t)
	d.assign(t, oppID)
	peer := d.supervisedPeer(t)
	detail := fmt.Sprintf("/erp/crm/contacts/%d", cid)
	tests.AssertInertia(t, tests.Visit(d.env.client.ActingAs(&peer)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"subject": nil})
	tests.AssertForbidden(t, d.env.client.ActingAs(&peer).PatchJSON(fmt.Sprintf("/erp/crm/oportunidades/%d/triagem", oppID), map[string]any{"subject": "Invadido"}))
	tests.AssertForbidden(t, d.env.client.ActingAs(&peer).PostJSON(detail+"/interactions", map[string]any{
		"opportunity_id": oppID, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Não deveria",
	}))
	tests.AssertForbidden(t, d.env.client.ActingAs(&peer).PatchJSON(fmt.Sprintf("/erp/crm/funil/oportunidades/%d/etapa", oppID), map[string]any{
		"stage_id": d.stageID(t, "Proposta enviada"),
	}))
	fuID, _ := db.SelectOne[int64](d.env.client.Context(), "SELECT id FROM follow_ups WHERE firm_id = ? AND opportunity_id = ? AND sequence = 1", d.env.firm.ID, oppID)
	tests.AssertForbidden(t, d.env.client.ActingAs(&peer).PostJSON(fmt.Sprintf("/erp/crm/follow-ups/%d/completion", fuID), map[string]any{}))
}

func TestMemberWithoutSupervisorIsViewOnly(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	cid, oppID := d.createOpp(t)
	d.assign(t, oppID)
	_, _ = db.Exec(d.env.client.Context(), "UPDATE firm_user SET supervisor_membership_id = NULL WHERE firm_id = ? AND id = ?", d.env.firm.ID, d.assistantID)
	d.env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": d.env.firm.ID, "id": oppID, "assistant_membership_id": nil})
	detail := fmt.Sprintf("/erp/crm/contacts/%d", cid)
	tests.AssertInertia(t, tests.Visit(d.env.client.ActingAs(&d.assistant)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"subject": nil})
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PatchJSON(fmt.Sprintf("/erp/crm/oportunidades/%d/triagem", oppID), map[string]any{"subject": "Tentativa"}))
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PostJSON(detail+"/interactions", map[string]any{
		"opportunity_id": oppID, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Tentativa",
	}))
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PatchJSON(fmt.Sprintf("/erp/crm/funil/oportunidades/%d/etapa", oppID), map[string]any{
		"stage_id": d.stageID(t, "Proposta enviada"),
	}))
}

func TestRemindersIncludeResponsibleLawyerAndAssistant(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	cid, oppID := d.createOpp(t)
	d.assign(t, oppID)
	fuID, _ := db.SelectOne[int64](d.env.client.Context(), "SELECT id FROM follow_ups WHERE firm_id = ? AND opportunity_id = ? AND sequence = 1", d.env.firm.ID, oppID)
	if _, err := crmfollowups.Sweep(d.env.client.Context(), time.Now().Add(30*24*time.Hour)); err != nil {
		t.Fatalf("sweep: %v", err)
	}
	assertLastActivity(t, d.env.client, d.env.firm.ID, "follow_up.due", fuID,
		fmt.Sprintf(`{"opportunity_id":%d,"contact_id":%d,"sequence":1,"recipient_member_ids":[%d,%d]}`, oppID, cid, d.supervisorID, d.assistantID))
}

func TestAutomaticDistributionExcludesSupervisedMembers(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	ctx := d.env.client.Context()
	lawyerID := d.memberID(t, d.lawyer.ID)
	_, _ = db.Exec(ctx, "UPDATE firms SET crm_auto_distribution_enabled = TRUE WHERE id = ?", d.env.firm.ID)
	_, _ = db.Exec(ctx, "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area) VALUES (?, ?, 'civel'), (?, ?, 'outro')",
		d.env.firm.ID, d.assistantID, d.env.firm.ID, lawyerID)
	d.env.client.ActingAs(&d.env.admin).WithoutRedirects().PostJSON("/erp/crm/contacts", map[string]any{
		"name": "Distribuição supervisionada", "practice_area": "civel",
	}).AssertRedirect("/erp/crm/contacts")
	responsible, _ := db.SelectOne[int64](ctx, "SELECT responsible_member_id FROM opportunities WHERE firm_id = ?", d.env.firm.ID)
	if responsible != lawyerID {
		t.Fatalf("responsible_member_id = %d, want %d", responsible, lawyerID)
	}
}

func TestTimelineShowsSummariesOnlyForAssistedOpportunities(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	cid, assisted := d.createOpp(t)
	d.assign(t, assisted)
	other := seedSecondOppAndInteractions(t, d, cid, assisted)
	_ = other
	detail := fmt.Sprintf("/erp/crm/contacts/%d", cid)
	tests.AssertInertia(t, tests.Visit(d.env.client.ActingAs(&d.assistant)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{
		"interactions.data.1.summary": "Resumo assistido", "interactions.data.0.kind": "nota",
	})
	peer := d.supervisedPeer(t)
	for _, viewer := range []string{"peer", "collab"} {
		u := peer
		if viewer == "collab" {
			u = d.env.collaborator
		}
		tests.AssertInertia(t, tests.Visit(d.env.client.ActingAs(&u)).Get(detail), "Erp/Crm/ContactDetail", map[string]any{"interactions.data.1.kind": "nota"})
	}
}

func seedSecondOppAndInteractions(t *testing.T, d supDemo, cid, assisted int64) int64 {
	t.Helper()
	d.env.client.ActingAs(&d.env.admin).WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/opportunities", cid), map[string]any{
		"title": "Outra oportunidade", "practice_area": "outro",
	}).AssertRedirectContains("/erp/crm/")
	other, _ := db.SelectOne[int64](d.env.client.Context(), "SELECT id FROM opportunities WHERE firm_id = ? AND contact_id = ? AND title = 'Outra oportunidade'", d.env.firm.ID, cid)
	detail := fmt.Sprintf("/erp/crm/contacts/%d", cid)
	d.env.client.ActingAs(&d.env.admin).WithoutRedirects().PostJSON(detail+"/interactions", map[string]any{"opportunity_id": assisted, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-03T10:00", "summary": "Resumo assistido"}).AssertRedirectContains(detail)
	d.env.client.ActingAs(&d.env.admin).WithoutRedirects().PostJSON(detail+"/interactions", map[string]any{"opportunity_id": other, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Resumo alheio"}).AssertRedirectContains(detail)

	return other
}

func TestSupervisedInteractionRequiresAnOpportunity(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	cid, oppID := d.createOpp(t)
	d.assign(t, oppID)
	body := map[string]any{"opportunity_id": nil, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Sem vínculo"}
	d.env.client.ActingAs(&d.assistant).PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/interactions", cid), body).AssertUnprocessable()
	peer := d.supervisedPeer(t)
	d.env.client.ActingAs(&peer).PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/interactions", cid), body).AssertUnprocessable()
	d.env.client.AssertDatabaseCount("contact_interactions", 0)
}

func TestTriageUpdateIsAuditedWithoutItsContent(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	cid, oppID := d.createOpp(t)
	d.assign(t, oppID)
	d.env.client.ActingAs(&d.assistant).WithoutRedirects().PatchJSON(fmt.Sprintf("/erp/crm/oportunidades/%d/triagem", oppID), map[string]any{
		"subject": "Assunto sigiloso", "description": "Descrição sigilosa",
	}).AssertRedirectContains(fmt.Sprintf("/erp/crm/contacts/%d", cid))
	assertLastActivity(t, d.env.client, d.env.firm.ID, "contact.triage_updated", cid,
		fmt.Sprintf(`{"contact_id":%d,"opportunity_id":%d}`, cid, oppID))
}

func TestDemoSupervisionOpportunityIsSeededOnce(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	ctx := d.env.client.Context()
	if err := seeders.SeedSupervisionOpportunity(ctx, d.env.firm.ID, d.supervisorID, d.assistantID); err != nil {
		t.Fatalf("first seed: %v", err)
	}
	if err := seeders.SeedSupervisionOpportunity(ctx, d.env.firm.ID, d.supervisorID, d.assistantID); err != nil {
		t.Fatalf("second seed: %v", err)
	}
	count, _ := db.SelectOne[int64](ctx, "SELECT count(*) FROM opportunities WHERE firm_id = ? AND assistant_membership_id = ?", d.env.firm.ID, d.assistantID)
	if count != 1 {
		t.Fatalf("assisted count = %d, want 1", count)
	}
}

func TestAssistantOwnDeactivationClearsTheAssignment(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	_, oppID := d.createOpp(t)
	d.assign(t, oppID)
	_, _ = db.Exec(d.env.client.Context(), "UPDATE firm_user SET active = false WHERE firm_id = ? AND id = ?", d.env.firm.ID, d.assistantID)
	d.env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": d.env.firm.ID, "id": oppID, "assistant_membership_id": nil})
}

func TestAssistantClearsWhenSupervisorChangesToAnotherLawyer(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	_, oppID := d.createOpp(t)
	d.assign(t, oppID)
	adminID := d.memberID(t, d.env.admin.ID)
	_, _ = db.Exec(d.env.client.Context(), "UPDATE firm_user SET supervisor_membership_id = ? WHERE firm_id = ? AND id = ?", adminID, d.env.firm.ID, d.assistantID)
	d.env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": d.env.firm.ID, "id": oppID, "assistant_membership_id": nil})
}

func TestAssistantCanCancelAFollowUpOfTheAssistedOpportunity(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	_, oppID := d.createOpp(t)
	d.assign(t, oppID)
	fuID, _ := db.SelectOne[int64](d.env.client.Context(), "SELECT id FROM follow_ups WHERE firm_id = ? AND opportunity_id = ? AND sequence = 1", d.env.firm.ID, oppID)
	d.env.client.ActingAs(&d.assistant).WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/follow-ups/%d/cancellation", fuID), map[string]any{}).AssertRedirect("/")
	d.env.client.AssertDatabaseHas("follow_ups", db.Values{"id": fuID, "status": "cancelled"})
}

func TestAssistantIsRefusedOnProposalsOpportunityEditsAndChecklistWrites(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	_, oppID := d.createOpp(t)
	d.assign(t, oppID)
	adminID := d.memberID(t, d.env.admin.ID)
	assertProposalWritesForbidden(t, d, oppID)
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PatchJSON(fmt.Sprintf("/erp/crm/funil/oportunidades/%d", oppID), map[string]any{
		"title": "Mudança", "practice_area": "civel", "responsible_member_id": adminID,
	}))
	assertChecklistWritesForbidden(t, d, oppID)
}

func assertProposalWritesForbidden(t *testing.T, d supDemo, oppID int64) {
	t.Helper()
	base := fmt.Sprintf("/erp/crm/oportunidades/%d/propostas", oppID)
	d.env.client.ActingAs(&d.env.admin).WithoutRedirects().PostJSON(base, map[string]any{}).AssertRedirectContains("/propostas")
	propID, _ := db.SelectOne[int64](d.env.client.Context(), "SELECT id FROM proposals WHERE firm_id = ? AND opportunity_id = ? ORDER BY id DESC LIMIT 1", d.env.firm.ID, oppID)
	ver := fmt.Sprintf("%s/%d", base, propID)
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PostJSON(base, map[string]any{}))
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PatchJSON(ver, map[string]any{}))
	for _, act := range []string{"enviar", "revisar", "aceitar", "recusar"} {
		tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PostJSON(ver+"/"+act, map[string]any{}))
	}
}

func assertChecklistWritesForbidden(t *testing.T, d supDemo, oppID int64) {
	t.Helper()
	tplID, _ := db.SelectOne[int64](d.env.client.Context(), "SELECT id FROM intake_checklist_templates WHERE firm_id = ? ORDER BY id LIMIT 1", d.env.firm.ID)
	d.env.client.ActingAs(&d.env.admin).WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/opportunities/%d/checklists/%d", oppID, tplID), map[string]any{}).AssertRedirectContains("/erp/crm/")
	itemID, _ := db.SelectOne[int64](d.env.client.Context(), "SELECT item.id FROM intake_checklist_items AS item JOIN intake_checklists AS cl ON cl.firm_id = item.firm_id AND cl.id = item.checklist_id WHERE item.firm_id = ? AND cl.opportunity_id = ? ORDER BY item.id LIMIT 1", d.env.firm.ID, oppID)
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PatchJSON(fmt.Sprintf("/erp/crm/checklist-templates/%d", tplID), map[string]any{"name": "Alterado"}))
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PostJSON(fmt.Sprintf("/erp/crm/opportunities/%d/checklists/%d", oppID, tplID), map[string]any{}))
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PatchJSON(fmt.Sprintf("/erp/crm/checklist-items/%d", itemID), map[string]any{}))
}

func TestAssignmentToAnOpportunityOfAnotherFirmIsNotFound(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	foreign := tests.FirmIn(t, d.env.client).Admin()
	ctx := d.env.client.Context()
	stageID, _ := db.SelectOne[int64](ctx, "INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES (?, 'Triagem externa', 900, 'open') RETURNING id", foreign.Membership.FirmID)
	cid, _ := db.SelectOne[int64](ctx, "INSERT INTO contacts (firm_id, name, email, contact_type, status, source, created_at, updated_at) VALUES (?, 'Contato externo', 'externo@example.test', 'lead', 'active', 'manual', now(), now()) RETURNING id", foreign.Membership.FirmID)
	foreignOpp, _ := db.SelectOne[int64](ctx, "INSERT INTO opportunities (firm_id, contact_id, stage_id, title) VALUES (?, ?, ?, 'Oportunidade externa') RETURNING id", foreign.Membership.FirmID, cid, stageID)
	d.env.client.ActingAs(&d.env.admin).PutJSON(fmt.Sprintf("/erp/crm/oportunidades/%d/assistente", foreignOpp), map[string]any{
		"assistant_membership_id": d.assistantID,
	}).AssertNotFound()
}

func TestAssistantCannotMoveACardOutOfATerminalStage(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	_, oppID := d.createOpp(t)
	d.assign(t, oppID)
	movePath := fmt.Sprintf("/erp/crm/funil/oportunidades/%d/etapa", oppID)
	d.env.client.ActingAs(&d.env.admin).WithoutRedirects().PatchJSON(movePath, map[string]any{
		"stage_id": d.stageID(t, "Perdido"), "loss_reason": "preco",
	}).AssertRedirectContains("/erp/crm/funil")
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PatchJSON(movePath, map[string]any{
		"stage_id": d.stageID(t, "Proposta enviada"),
	}))
}

func TestDatabaseRejectsCrossFirmSupervisorsAndMissingSupervisionKind(t *testing.T) {
	t.Parallel()
	d := seedSupDemo(t)
	ctx := d.env.client.Context()
	foreign := tests.FirmIn(t, d.env.client).Admin()
	if err := db.Transaction(ctx, func(txCtx context.Context) error {
		_, err := db.Exec(txCtx, "UPDATE firm_user SET supervisor_membership_id = ? WHERE firm_id = ? AND id = ?", foreign.Membership.ID, d.env.firm.ID, d.assistantID)
		return err
	}); err == nil {
		t.Fatalf("expected SQL rejection for cross-firm supervisor")
	}
	if err := db.Transaction(ctx, func(txCtx context.Context) error {
		_, err := db.Exec(txCtx, "UPDATE firm_user SET supervision_kind = NULL WHERE firm_id = ? AND id = ?", d.env.firm.ID, d.assistantID)
		return err
	}); err == nil {
		t.Fatalf("expected SQL rejection for NULL supervision_kind on SupervisedLawyer")
	}
	d.env.client.AssertDatabaseHas("firm_user", db.Values{"id": d.assistantID, "supervisor_membership_id": d.supervisorID, "supervision_kind": "estagiario"})
}
