package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestFunnelLogsOpportunityAndStageChangesWithIdsOnly(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	contactID, intakeCard := funnelIntake(t, env.client, env.firm.ID, env.admin, "Registro")
	env.client.AssertDatabaseHas("activity_log", db.Values{"firm_id": env.firm.ID, "action": "opportunity.created", "subject_id": intakeCard})
	created := assertOpportunityUpdateAuditIDs(t, env, contactID)
	assertStageLifecycleAuditIDs(t, env)
	leaked, _ := db.SelectOne[int64](env.client.Context(), `SELECT count(*) FROM activity_log WHERE firm_id = ?
		AND (metadata::text ILIKE '%reservad%' OR metadata::text ILIKE '%renomeada%')`, env.firm.ID)
	if leaked != 0 || created == 0 {
		t.Fatalf("leaked=%d created=%d", leaked, created)
	}
}

func assertOpportunityUpdateAuditIDs(t *testing.T, env funnelEnv, contactID int64) int64 {
	t.Helper()
	memberID, _ := db.SelectOne[int64](env.client.Context(),
		"SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ? AND active", env.firm.ID, env.admin.ID)
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/opportunities", contactID),
		map[string]any{"title": "Título reservado", "practice_area": "civel"}).AssertRedirectContains("/erp/crm/contacts/")
	created, _ := db.SelectOne[int64](env.client.Context(),
		"SELECT id FROM opportunities WHERE firm_id = ? AND title = 'Título reservado'", env.firm.ID)
	env.client.ActingAs(&env.admin).WithoutRedirects().PatchJSON(fmt.Sprintf("%s/oportunidades/%d", funnelBoardPath, created),
		map[string]any{"title": "Outro título reservado", "practice_area": "civel", "responsible_member_id": memberID}).AssertRedirectContains("/erp/crm/contacts/")
	assertExactActivityMetadata(t, env, "opportunity.created", created, map[string]any{"contact_id": float64(contactID), "stage_id": float64(funnelStageID(t, env.client, env.firm.ID, "Novo")), "responsible_member_id": nil})
	assertExactActivityMetadata(t, env, "opportunity.updated", created, map[string]any{"contact_id": float64(contactID), "from_responsible_member_id": nil, "to_responsible_member_id": float64(memberID)})
	assertExactActivityMetadata(t, env, "opportunity.reassigned", created, map[string]any{"from_responsible_member_id": nil, "to_responsible_member_id": float64(memberID)})
	return created
}

func assertStageLifecycleAuditIDs(t *testing.T, env funnelEnv) {
	t.Helper()
	adm := env.client.ActingAs(&env.admin).WithoutRedirects()
	adm.PostJSON(funnelBoardPath+"/etapas", map[string]any{"name": "Etapa reservada"}).AssertRedirect(funnelBoardPath)
	added := funnelStageID(t, env.client, env.firm.ID, "Etapa reservada")
	adm.PatchJSON(fmt.Sprintf("%s/etapas/%d", funnelBoardPath, added), map[string]any{"name": "Etapa renomeada"}).AssertRedirect(funnelBoardPath)
	adm.PatchJSON(fmt.Sprintf("%s/etapas/%d/posicao", funnelBoardPath, added), map[string]any{"direction": "earlier"}).AssertRedirect(funnelBoardPath)
	proposal := funnelStageID(t, env.client, env.firm.ID, "Proposta enviada")
	adm.DeleteJSON(fmt.Sprintf("%s/etapas/%d", funnelBoardPath, added)).AssertRedirect(funnelBoardPath)
	assertExactActivityMetadata(t, env, "funnel_stage.created", added, map[string]any{"position": float64(4)})
	assertExactActivityMetadata(t, env, "funnel_stage.renamed", added, map[string]any{})
	assertExactActivityMetadata(t, env, "funnel_stage.reordered", added, map[string]any{"from_position": float64(4), "to_position": float64(3), "swapped_with_stage_id": float64(proposal)})
	assertExactActivityMetadata(t, env, "funnel_stage.removed", added, map[string]any{"position": float64(3)})
}

func assertExactActivityMetadata(t *testing.T, env funnelEnv, action string, subjectID int64, want map[string]any) {
	t.Helper()
	row, err := db.SelectOne[models.ActivityLog](env.client.Context(),
		"SELECT id, firm_id, user_id, action, subject_type, subject_id, metadata, created_at FROM activity_log WHERE firm_id = ? AND action = ? AND subject_id = ? ORDER BY id DESC LIMIT 1",
		env.firm.ID, action, subjectID)
	if err != nil {
		t.Fatalf("%s(%d): %v", action, subjectID, err)
	}
	if len(row.Metadata.V) != len(want) {
		t.Fatalf("%s metadata=%#v want=%#v", action, row.Metadata.V, want)
	}
	for k, v := range want {
		if row.Metadata.V[k] != v {
			t.Fatalf("%s metadata[%s]=%#v want=%#v", action, k, row.Metadata.V[k], v)
		}
	}
}

func TestFunnelBoardShowsRecentOutcomesAndCountsOlderOnes(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	won, lost := funnelStageID(t, env.client, env.firm.ID, "Ganho"), funnelStageID(t, env.client, env.firm.ID, "Perdido")
	var ids []int64
	for _, name := range []string{"Recente", "Antiga", "Perda antiga", "Aberta"} {
		_, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, name)
		ids = append(ids, oppID)
	}
	seedBoardAgeFixtures(env, won, lost, ids[0], ids[1], ids[2], ids[3])
	res := tests.Visit(env.client.ActingAs(&env.admin)).Get(funnelBoardPath)
	assertBoardOutcomeBuckets(t, res, won, lost, ids[0], ids[1], ids[2], ids[3])
}

func seedBoardAgeFixtures(env funnelEnv, won, lost, recent, old, oldLoss, open int64) {
	_, _ = db.Exec(env.client.Context(), "UPDATE opportunities SET stage_id = ?, status = 'won', won_at = now() - interval '89 days' WHERE id = ?", won, recent)
	_, _ = db.Exec(env.client.Context(), "UPDATE opportunities SET stage_id = ?, status = 'won', won_at = now() - interval '91 days' WHERE id = ?", won, old)
	_, _ = db.Exec(env.client.Context(), "UPDATE opportunities SET stage_id = ?, status = 'lost', loss_reason = 'preco', lost_at = now() - interval '200 days', created_at = now() - interval '400 days' WHERE id = ?", lost, oldLoss)
	_, _ = db.Exec(env.client.Context(), "UPDATE opportunities SET created_at = now() - interval '400 days' WHERE id = ?", open)
}

func assertBoardOutcomeBuckets(t *testing.T, res *webtest.Response, won, lost, recent, old, oldLoss, open int64) {
	t.Helper()
	res.AssertOK().AssertInertiaMatches(func(props *webtest.JSON) {
		props.Count("opportunities", 2).
			Equals("opportunities.0.id", recent).Equals("opportunities.1.id", open).
			Count("older_outcomes", 2).Equals("older_outcomes.0.practice_area", "outro").Etc()
	})
	_ = old
	_ = oldLoss
	_ = won
	_ = lost
}

func TestFunnelInteractionsResolveTheOpportunityBeforeValidation(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	contactID, _ := funnelIntake(t, env.client, env.firm.ID, env.admin, "Primeiro")
	_, otherOpp := funnelIntake(t, env.client, env.firm.ID, env.admin, "Segundo")
	for _, id := range []int64{otherOpp, 999_999_999} {
		env.client.ActingAs(&env.admin).PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/interactions", contactID),
			map[string]any{"kind": "invalido", "summary": "", "opportunity_id": id}).AssertNotFound()
	}
}

func TestFunnelStageNamesAreUniquePerFirmIgnoringCaseAndAccents(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	novo := funnelStageID(t, env.client, env.firm.ID, "Novo")
	adm := env.client.ActingAs(&env.admin)
	for _, name := range []string{"triagem", "  REUNIAO ", "Proposta Enviada"} {
		adm.PostJSON(funnelBoardPath+"/etapas", map[string]any{"name": name}).AssertStatus(422).AssertSee("Já existe uma etapa com este nome.")
	}
	adm.PatchJSON(fmt.Sprintf("%s/etapas/%d", funnelBoardPath, novo), map[string]any{"name": "Ganho"}).AssertStatus(422)
	adm.WithoutRedirects().PatchJSON(fmt.Sprintf("%s/etapas/%d", funnelBoardPath, novo), map[string]any{"name": "NOVO"}).AssertRedirect(funnelBoardPath)
	assertStageUniqueDBIndex(t, env)
}

func assertStageUniqueDBIndex(t *testing.T, env funnelEnv) {
	t.Helper()
	other := tests.FirmIn(t, env.client)
	if _, err := db.Exec(env.client.Context(), "INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES (?, 'Triágem', 9, 'open')", env.firm.ID); err == nil {
		t.Fatal("expected duplicate accent-folded stage name to fail")
	}
	for _, firmID := range []int64{other.Model.ID, env.firm.ID} {
		if _, err := db.Exec(env.client.Context(), "INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES (?, 'Retorno', 9, 'open')", firmID); err != nil {
			t.Fatal(err)
		}
	}
}

func TestIntakeDistributesByAreaAndOpenLoad(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	first, second := setupAutoDistributionPool(t, env)
	lastOpp := assertRoundRobinAndTimestampTiebreaker(t, env, first, second)
	assertExactPracticeAreaBeatsLoad(t, env, first, second, lastOpp)
}

func setupAutoDistributionPool(t *testing.T, env funnelEnv) (int64, int64) {
	t.Helper()
	_, _ = db.Exec(env.client.Context(), "UPDATE firms SET crm_auto_distribution_enabled = TRUE WHERE id = ?", env.firm.ID)
	_, _ = db.Exec(env.client.Context(), `INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
		SELECT firm_id, id, 'outro' FROM firm_user WHERE firm_id = ?`, env.firm.ID)
	ids, err := db.Select[int64](env.client.Context(), `SELECT m.id FROM firm_user m JOIN profiles p ON p.id = m.profile_id
		WHERE m.firm_id = ? AND p.name IN ('Administrator', 'AutonomousLawyer') ORDER BY m.id`, env.firm.ID)
	if err != nil || len(ids) != 2 {
		t.Fatalf("eligible=%v err=%v", ids, err)
	}
	return ids[0], ids[1]
}

func assertRoundRobinAndTimestampTiebreaker(t *testing.T, env funnelEnv, first, second int64) int64 {
	t.Helper()
	_, _ = db.Exec(env.client.Context(), "UPDATE firm_user SET last_assigned_at = now() WHERE firm_id = ? AND id = ?", env.firm.ID, first)
	var lastOpp int64
	for i, want := range []int64{second, first, second, first} {
		if i == 2 {
			_, _ = db.Exec(env.client.Context(), "UPDATE firm_user SET last_assigned_at = now() - interval '1 day' WHERE firm_id = ? AND id = ?", env.firm.ID, second)
		}
		_, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, fmt.Sprintf("Lead %d", i))
		lastOpp = oppID
		env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": env.firm.ID, "id": oppID, "responsible_member_id": want})
		cnt, _ := db.SelectOne[int64](env.client.Context(), "SELECT count(*) FROM follow_ups WHERE firm_id = ? AND opportunity_id = ? AND responsible_member_id = ?", env.firm.ID, oppID, want)
		if cnt != 3 {
			t.Fatalf("follow_ups count=%d want=3", cnt)
		}
	}
	return lastOpp
}

func assertExactPracticeAreaBeatsLoad(t *testing.T, env funnelEnv, first, second, lastOpp int64) {
	t.Helper()
	lost := funnelStageID(t, env.client, env.firm.ID, "Perdido")
	reason := "preco"
	moveFunnelCard(t, env.client, env.admin, lastOpp, lost, &reason)
	_, _ = db.Exec(env.client.Context(), "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area) VALUES (?, ?, 'civel')", env.firm.ID, second)
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON("/erp/crm/contacts", map[string]any{"name": "Área exata com maior carga", "practice_area": "civel"}).AssertRedirect("/erp/crm/contacts")
	oppID, _ := db.SelectOne[int64](env.client.Context(), "SELECT o.id FROM opportunities o JOIN contacts c ON c.id = o.contact_id WHERE o.firm_id = ? AND c.name = 'Área exata com maior carga'", env.firm.ID)
	env.client.AssertDatabaseHas("opportunities", db.Values{"id": oppID, "responsible_member_id": second})
	moveFunnelCard(t, env.client, env.admin, oppID, lost, &reason)
	assertDistributionFallbackAfterLoss(t, env, first, second)
}

func assertDistributionFallbackAfterLoss(t *testing.T, env funnelEnv, first, second int64) {
	t.Helper()
	_, _ = db.Exec(env.client.Context(), "UPDATE firm_user SET last_assigned_at = now() - interval '1 day' WHERE firm_id = ? AND id = ?", env.firm.ID, second)
	_, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Carga sem encerrados")
	env.client.AssertDatabaseHas("opportunities", db.Values{"id": oppID, "responsible_member_id": first})
	assertExactActivityMetadata(t, env, "opportunity.auto_assigned", oppID, map[string]any{
		"firm_user_id": float64(first), "opportunity_id": float64(oppID), "candidate_count": float64(2), "score": float64(1),
	})
	env.client.ActingAs(&env.admin).PostJSON("/erp/crm/contacts", map[string]any{"name": "Lead inválido", "practice_area": "invalid"}).AssertStatus(422)
}

func TestDistributionSettingsAndCandidatePoolAreFirmScoped(t *testing.T) {
	t.Parallel()
	env := seedFunnelEnv(t)
	other := tests.FirmIn(t, env.client)
	foreignMember := other.Admin()
	env.client.ActingAs(&env.admin).PatchJSON(fmt.Sprintf("/adm/users/%d/practice-areas", foreignMember.Membership.ID), map[string]any{"practice_areas": false}).AssertNotFound()
	tests.AssertForbidden(t, env.client.ActingAs(&env.collaborator).PatchJSON("/adm/lead-distribution", map[string]any{"enabled": true}))
	adminMemberID := assertAdminPracticeAreaUpdate(t, env)
	assertAutoAssignedFallbackAfterEnabling(t, env, adminMemberID, foreignMember.Membership.ID)
}

func assertAdminPracticeAreaUpdate(t *testing.T, env funnelEnv) int64 {
	t.Helper()
	adminMemberID, _ := db.SelectOne[int64](env.client.Context(), "SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ? AND active", env.firm.ID, env.admin.ID)
	areasPath := fmt.Sprintf("/adm/users/%d/practice-areas", adminMemberID)
	env.client.ActingAs(&env.admin).WithoutRedirects().PatchJSON(areasPath, map[string]any{"practice_areas": []string{"outro"}}).AssertRedirect("/adm/users")
	env.client.ActingAs(&env.admin).PatchJSON(areasPath, map[string]any{"practice_areas": []string{"civel", "invalid"}}).AssertStatus(422)
	_, offOpp := funnelIntake(t, env.client, env.firm.ID, env.admin, "Desativado")
	env.client.AssertDatabaseHas("opportunities", db.Values{"id": offOpp, "responsible_member_id": nil})
	return adminMemberID
}

func assertAutoAssignedFallbackAfterEnabling(t *testing.T, env funnelEnv, adminMemberID, foreignMemberID int64) {
	t.Helper()
	env.client.ActingAs(&env.admin).WithoutRedirects().PatchJSON("/adm/lead-distribution", map[string]any{"enabled": true}).AssertRedirect("/adm/users")
	_, _ = db.Exec(env.client.Context(), "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area) SELECT firm_id, id, 'civel' FROM firm_user WHERE firm_id = ? OR id = ?", env.firm.ID, foreignMemberID)
	_, _ = db.Exec(env.client.Context(), "UPDATE firm_user m SET active = false FROM profiles p WHERE m.firm_id = ? AND m.profile_id = p.id AND p.name = 'AutonomousLawyer'", env.firm.ID)
	for _, tc := range []struct {
		name, area string
		score      float64
	}{{"Área específica", "civel", 0}, {"Fallback", "criminal", 1}} {
		env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON("/erp/crm/contacts", map[string]any{"name": tc.name, "practice_area": tc.area}).AssertRedirect("/erp/crm/contacts")
		oppID, _ := db.SelectOne[int64](env.client.Context(), "SELECT o.id FROM opportunities o JOIN contacts c ON c.id = o.contact_id WHERE o.firm_id = ? AND c.name = ?", env.firm.ID, tc.name)
		env.client.AssertDatabaseHas("opportunities", db.Values{"id": oppID, "practice_area": tc.area, "responsible_member_id": adminMemberID})
		assertExactActivityMetadata(t, env, "opportunity.auto_assigned", oppID, map[string]any{"firm_user_id": float64(adminMemberID), "opportunity_id": float64(oppID), "candidate_count": float64(1), "score": tc.score})
	}
	env.client.ActingAs(&env.admin).WithoutRedirects().PatchJSON(fmt.Sprintf("/adm/users/%d/practice-areas", adminMemberID), map[string]any{"practice_areas": []string{}}).AssertRedirect("/adm/users")
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON("/erp/crm/contacts", map[string]any{"name": "Sem responsável", "practice_area": "civel"}).AssertRedirect("/erp/crm/contacts")
	env.client.AssertDatabaseHas("opportunities", db.Values{"firm_id": env.firm.ID, "practice_area": "civel", "responsible_member_id": nil})
}
