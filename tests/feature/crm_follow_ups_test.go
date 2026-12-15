package feature_test

import (
	"context"
	"errors"
	"fmt"
	"net/url"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/event"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/events"
	"github.com/luisfelipeluis49/actaz/jobs"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/services/crmfollowups"
	"github.com/luisfelipeluis49/actaz/support/crmdates"
	"github.com/luisfelipeluis49/actaz/support/zone"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestIntakeCreatesExactlyThreeFollowUps(t *testing.T) {
	env := seedFunnelEnv(t)
	services.From(env.client.Context()).SiteCapturer = crmcapture.SiteCapturer{}
	expected := crmdates.FollowUpDates(date.Now(env.client.Context()).In(zone.Location))
	contactID, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Lead com follow-up")
	rows := fuRowsOf(t, env.client, env.firm.ID, oppID)
	if len(rows) != 3 {
		t.Fatalf("got %d follow-ups, want 3", len(rows))
	}
	for i, row := range rows {
		if row.Sequence != i+1 || row.DueOn != date.Of(expected[i]) || row.Status != "pending" || row.ResponsibleMemberID != nil {
			t.Fatalf("row %d mismatch: %+v", i, row)
		}
		env.client.AssertDatabaseHas("activity_log", map[string]any{
			"firm_id": env.firm.ID, "user_id": env.admin.ID, "action": "follow_up.created", "subject_type": "FollowUp", "subject_id": row.ID,
		})
	}
	assertManualOppFollowUpCount(t, env, contactID)
	assertPublicIntakeFollowUps(t, env)
}

func assertManualOppFollowUpCount(t *testing.T, env funnelEnv, contactID int64) {
	t.Helper()
	env.client.ActingAs(&env.admin).WithoutRedirects().
		PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/opportunities", contactID), map[string]any{"title": "Outra demanda", "practice_area": "civel"}).
		AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", contactID))
	count, _ := db.SelectOne[int64](env.client.Context(), "SELECT count(*) FROM follow_ups WHERE firm_id = ? AND contact_id = ?", env.firm.ID, contactID)
	if count != 3 {
		t.Fatalf("manual opportunity added follow-ups: count = %d, want 3", count)
	}
}

func assertPublicIntakeFollowUps(t *testing.T, env funnelEnv) {
	t.Helper()
	env.client.From("/contato").WithoutRedirects().Post("/contato", url.Values{
		"first_name": {"Paulo"}, "last_name": {"Lima"}, "email": {"paulo@example.com"},
		"phone": {"11999990000"}, "message": {"Mensagem do formulário."}, "privacy_acknowledged": {"1"},
	}).AssertRedirect("/contato")
	env.client.From("/").WithoutRedirects().Post("/chatbot/leads", url.Values{
		"name": {"Marina Alves"}, "email": {"marina@example.com"},
		"subject": {"Consulta"}, "description": {"Detalhes."}, "privacy_acknowledged": {"1"},
	}).AssertRedirect("/")
	for _, email := range []string{"paulo@example.com", "marina@example.com"} {
		n, _ := db.SelectOne[int64](env.client.Context(),
			"SELECT count(*) FROM follow_ups f JOIN contacts c ON c.firm_id = f.firm_id AND c.id = f.contact_id WHERE f.firm_id = ? AND c.email = ? AND f.status = 'pending'",
			env.firm.ID, email)
		if n != 3 {
			t.Fatalf("%s pending follow-ups = %d, want 3", email, n)
		}
	}
}

func TestAnInboundReplyCancelsTheFollowUps(t *testing.T) {
	env := seedFunnelEnv(t)
	contactID, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Responde")
	logInteraction := func(dir string) {
		env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/contacts/%d/interactions", contactID), map[string]any{
			"kind": "ligacao", "direction": dir, "occurred_at": "2026-12-03T09:00", "summary": "Contato.",
		}).AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", contactID))
	}
	logInteraction("saida")
	logInteraction("interna")
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, oppID), "pending", "")
	dispatchCorrectionInteraction(t, env.client.Context(), env.firm.ID, env.admin.ID, contactID)
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, oppID), "pending", "")
	logInteraction("entrada")
	rows := fuRowsOf(t, env.client, env.firm.ID, oppID)
	assertFUStatuses(t, rows, "cancelled", "replied")
	for _, row := range rows {
		env.client.AssertDatabaseHas("activity_log", map[string]any{"firm_id": env.firm.ID, "user_id": env.admin.ID, "action": "follow_up.cancelled", "subject_id": row.ID})
	}
}

func dispatchCorrectionInteraction(t *testing.T, ctx context.Context, firmID, userID, contactID int64) {
	t.Helper()
	corr := int64(1)
	if err := event.Dispatch(ctx, events.ContactInteractionLogged{
		FirmID: firmID, ActorUserID: &userID, ContactID: contactID,
		InteractionID: 1, Direction: "entrada", CorrectsInteractionID: &corr,
	}); err != nil {
		t.Fatal(err)
	}
}

func TestLosingOrWinningCancelsAndReopeningDoesNotRecreate(t *testing.T) {
	env := seedFunnelEnv(t)
	novo := funnelStageID(t, env.client, env.firm.ID, "Novo")
	for _, tc := range []struct{ name, target, reason string }{{"Perde", "Perdido", "lost"}, {"Ganha", "Ganho", "won"}} {
		_, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, tc.name)
		targetID := funnelStageID(t, env.client, env.firm.ID, tc.target)
		var loss *string
		if tc.reason == "lost" {
			s := "sem_retorno"
			loss = &s
		}
		moveFunnelCard(t, env.client, env.admin, oppID, targetID, loss)
		assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, oppID), "cancelled", tc.reason)
		moveFunnelCard(t, env.client, env.admin, oppID, novo, nil)
		assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, oppID), "cancelled", tc.reason)
	}
}

func TestCancellationRollsBackWithTheTriggeringChange(t *testing.T) {
	env := seedFunnelEnv(t)
	_, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Reverte")
	sentinel := errors.New("rollback")
	err := db.Transaction(env.client.Context(), func(ctx context.Context) error {
		if err := event.Dispatch(ctx, events.OpportunityLost{FirmID: env.firm.ID, OpportunityID: oppID}); err != nil {
			return err
		}
		n, err := db.SelectOne[int64](ctx, "SELECT count(*) FROM follow_ups WHERE firm_id = ? AND opportunity_id = ? AND status = 'cancelled'", env.firm.ID, oppID)
		if err != nil || n != 3 {
			t.Fatalf("inside tx cancelled = %d (err=%v), want 3", n, err)
		}
		return sentinel
	})
	if !errors.Is(err, sentinel) {
		t.Fatalf("expected rollback sentinel, got %v", err)
	}
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, oppID), "pending", "")
}

func TestTheSweepMarksDueOnceInSaoPauloTime(t *testing.T) {
	env := seedFunnelEnv(t)
	lawyer := userByEmail(t, env.client, "autonomo@gammarogoncalves.com.br")
	_, unassigned := funnelIntake(t, env.client, env.firm.ID, env.admin, "Sem responsável")
	_, assigned := funnelIntake(t, env.client, env.firm.ID, env.admin, "Com responsável")
	lawyerMember := fuMemberID(t, env.client, lawyer, env.firm.ID)
	fuAssign(t, env.client, env.admin, assigned, &lawyerMember)
	_, _ = db.Exec(env.client.Context(),
		`UPDATE follow_ups SET due_on = CASE sequence WHEN 1 THEN DATE '2027-03-10' WHEN 2 THEN DATE '2027-03-15' ELSE DATE '2027-03-23' END WHERE firm_id = ?`,
		env.firm.ID)
	assertFUSweep(t, env.client, "2027-03-10T02:30:00Z", 0, 0)
	assertFUSweep(t, env.client, "2027-03-10T03:30:00Z", 2, 0)
	assertFUSweep(t, env.client, "2027-03-10T04:30:00Z", 0, 0)
	assertFirstDueAndCompleteSweep(t, env, unassigned, assigned)
}

func assertFirstDueAndCompleteSweep(t *testing.T, env funnelEnv, unassigned, assigned int64) {
	t.Helper()
	for _, oppID := range []int64{unassigned, assigned} {
		rows := fuRowsOf(t, env.client, env.firm.ID, oppID)
		if rows[0].Status != "due" || rows[1].Status != "pending" || rows[2].Status != "pending" {
			t.Fatalf("unexpected statuses for opp %d: %+v", oppID, rows)
		}
		if fuActivityCount(t, env.client, env.firm.ID, "follow_up.due", rows[0].ID) != 1 {
			t.Fatalf("expected 1 follow_up.due activity for %d", rows[0].ID)
		}
	}
	assertFUSweep(t, env.client, "2027-03-23T12:00:00Z", 4, 0)
	env.client.Attempt(jobs.SweepFollowUps{}).AssertSucceeded()
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, assigned), "due", "")
}

func TestTheSweepGuardsAgainstMissedEvents(t *testing.T) {
	env := seedFunnelEnv(t)
	_, lostCard := funnelIntake(t, env.client, env.firm.ID, env.admin, "Perdido sem evento")
	repliedContact, repliedCard := funnelIntake(t, env.client, env.firm.ID, env.admin, "Respondeu sem evento")
	_, openCard := funnelIntake(t, env.client, env.firm.ID, env.admin, "Aberto")
	lostStage := funnelStageID(t, env.client, env.firm.ID, "Perdido")
	_, _ = db.Exec(env.client.Context(), "UPDATE opportunities SET stage_id = ?, status = 'lost', lost_at = now(), loss_reason = 'sem_retorno' WHERE firm_id = ? AND id = ?", lostStage, env.firm.ID, lostCard)
	_, _ = db.Exec(env.client.Context(), "INSERT INTO contact_interactions (firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary) VALUES (?, ?, ?, 'whatsapp', 'entrada', now(), 'Resposta.')", env.firm.ID, repliedContact, env.admin.ID)
	_, _ = db.Exec(env.client.Context(), "UPDATE follow_ups SET due_on = DATE '2027-01-04' WHERE firm_id = ?", env.firm.ID)
	_, _ = db.Exec(env.client.Context(), "UPDATE follow_ups SET status = 'due', reminded_at = now() WHERE firm_id = ? AND opportunity_id = ? AND sequence = 1", env.firm.ID, lostCard)
	assertFUSweep(t, env.client, "2027-01-04T12:00:00Z", 3, 6)
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, lostCard), "cancelled", "lost")
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, repliedCard), "cancelled", "replied")
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, openCard), "due", "")
	assertFUSweep(t, env.client, "2027-01-04T13:00:00Z", 0, 0)
}

func TestTheResponsibleLawyerFollowsTheOpportunity(t *testing.T) {
	env := seedFunnelEnv(t)
	lawyer := userByEmail(t, env.client, "autonomo@gammarogoncalves.com.br")
	_, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Responsável")
	lawyerMember := fuMemberID(t, env.client, lawyer, env.firm.ID)
	_, _ = db.Exec(env.client.Context(), "UPDATE follow_ups SET status = 'done', done_by_id = ?, done_at = now() WHERE firm_id = ? AND opportunity_id = ? AND sequence = 1", env.admin.ID, env.firm.ID, oppID)
	fuAssign(t, env.client, env.admin, oppID, &lawyerMember)
	rows := fuRowsOf(t, env.client, env.firm.ID, oppID)
	if rows[0].ResponsibleMemberID != nil || *rows[1].ResponsibleMemberID != lawyerMember || *rows[2].ResponsibleMemberID != lawyerMember {
		t.Fatalf("unexpected responsible members after assign: %+v", rows)
	}
	_, _ = db.Exec(env.client.Context(), "UPDATE firm_user SET active = false WHERE firm_id = ? AND id = ?", env.firm.ID, lawyerMember)
	for _, row := range fuRowsOf(t, env.client, env.firm.ID, oppID) {
		if row.ResponsibleMemberID != nil {
			t.Fatalf("expected nil responsible_member_id after deactivation, got %+v", row)
		}
	}
}

func TestOnlyTheResponsibleLawyerOrAnAdministratorHandlesAFollowUp(t *testing.T) {
	env := seedFunnelEnv(t)
	lawyer := userByEmail(t, env.client, "autonomo@gammarogoncalves.com.br")
	contactID, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Regra seis")
	rows := fuRowsOf(t, env.client, env.firm.ID, oppID)
	first, second, third := rows[0].ID, rows[1].ID, rows[2].ID
	for _, u := range []models.User{lawyer, env.collaborator} {
		env.client.ActingAs(&u).PostJSON(fmt.Sprintf("%s/%d/completion", followUpsPage, first), map[string]any{}).AssertForbidden()
		env.client.ActingAs(&u).PostJSON(fmt.Sprintf("%s/%d/cancellation", followUpsPage, first), map[string]any{}).AssertForbidden()
	}
	contactPath := fmt.Sprintf("/erp/crm/contacts/%d", contactID)
	env.client.ActingAs(&env.admin).From(contactPath).WithoutRedirects().PostJSON(fmt.Sprintf("%s/%d/completion", followUpsPage, first), map[string]any{}).AssertRedirect(contactPath)
	env.client.AssertDatabaseHas("follow_ups", map[string]any{"id": first, "status": "done", "done_by_id": env.admin.ID})
	env.client.ActingAs(&env.admin).PostJSON(fmt.Sprintf("%s/%d/completion", followUpsPage, first), map[string]any{}).AssertStatus(422)
	assertAssignedAndForeignFollowUpHandling(t, env, lawyer, oppID, second, third, contactPath)
}

func assertAssignedAndForeignFollowUpHandling(t *testing.T, env funnelEnv, lawyer models.User, oppID, second, third int64, contactPath string) {
	t.Helper()
	lawyerMember := fuMemberID(t, env.client, lawyer, env.firm.ID)
	fuAssign(t, env.client, env.admin, oppID, &lawyerMember)
	env.client.ActingAs(&env.collaborator).PostJSON(fmt.Sprintf("%s/%d/completion", followUpsPage, second), map[string]any{}).AssertForbidden()
	env.client.ActingAs(&lawyer).WithoutRedirects().PostJSON(fmt.Sprintf("%s/%d/completion", followUpsPage, second), map[string]any{"open_interaction": true}).AssertRedirect(contactPath + "?registrar=interacao")
	env.client.ActingAs(&lawyer).From(followUpsPage).WithoutRedirects().PostJSON(fmt.Sprintf("%s/%d/cancellation", followUpsPage, third), map[string]any{}).AssertRedirect(followUpsPage)
	env.client.AssertDatabaseHas("follow_ups", map[string]any{"id": third, "status": "cancelled", "cancel_reason": "manual", "cancelled_by_id": lawyer.ID})
	_, otherOpp := funnelIntake(t, env.client, env.firm.ID, env.admin, "Outro responsável")
	adminMember := fuMemberID(t, env.client, env.admin, env.firm.ID)
	fuAssign(t, env.client, env.admin, otherOpp, &adminMember)
	otherFirst := fuRowsOf(t, env.client, env.firm.ID, otherOpp)[0].ID
	env.client.ActingAs(&lawyer).PostJSON(fmt.Sprintf("%s/%d/cancellation", followUpsPage, otherFirst), map[string]any{}).AssertForbidden()
}

func TestPagesListFollowUpsByRole(t *testing.T) {
	env := seedFunnelEnv(t)
	lawyer := userByEmail(t, env.client, "autonomo@gammarogoncalves.com.br")
	contactID, unassigned := funnelIntake(t, env.client, env.firm.ID, env.admin, "Listagem")
	_, assigned := funnelIntake(t, env.client, env.firm.ID, env.admin, "Do advogado")
	lawyerMember := fuMemberID(t, env.client, lawyer, env.firm.ID)
	fuAssign(t, env.client, env.admin, assigned, &lawyerMember)
	res := tests.Visit(env.client.ActingAs(&env.collaborator)).Get(fmt.Sprintf("/erp/crm/contacts/%d", contactID)).
		AssertProp("follow_ups.0.opportunity_id", unassigned).AssertProp("follow_ups.0.can_handle", false)
	assertPropLen(t, res, "follow_ups", 3)
	tests.Visit(env.client.ActingAs(&env.admin)).Get(fmt.Sprintf("/erp/crm/contacts/%d", contactID)).AssertProp("follow_ups.0.can_handle", true)
	assertFollowUpIndexRoleViews(t, env, lawyer, unassigned, assigned)
}

func assertFollowUpIndexRoleViews(t *testing.T, env funnelEnv, lawyer models.User, unassigned, assigned int64) {
	t.Helper()
	res := tests.AssertInertia(t, tests.Visit(env.client.ActingAs(&env.admin)).Get(followUpsPage), "Erp/Crm/FollowUps", map[string]any{
		"auth.can_receive_follow_ups": true, "view_all": true, "filters.responsible": "all",
	})
	assertPropLen(t, res, "follow_ups.data", 6)
	res = tests.Visit(env.client.ActingAs(&env.admin)).Get(followUpsPage+"?responsible=mine_or_unassigned").AssertProp("follow_ups.data.0.opportunity_id", unassigned)
	assertPropLen(t, res, "follow_ups.data", 3)
	res = tests.Visit(env.client.ActingAs(&lawyer)).Get(followUpsPage+"?responsible=all").
		AssertProp("auth.can_receive_follow_ups", true).AssertProp("view_all", false).
		AssertProp("follow_ups.data.0.opportunity_id", assigned).AssertProp("follow_ups.data.0.can_handle", true)
	assertPropLen(t, res, "follow_ups.data", 3)
	res = tests.Visit(env.client.ActingAs(&env.collaborator)).Get(followUpsPage).AssertProp("auth.can_receive_follow_ups", false)
	assertPropLen(t, res, "follow_ups.data", 0)
	res = tests.Visit(env.client.ActingAs(&env.admin)).Get(funnelBoardPath).AssertProp("opportunities.0.follow_up_due", false)
	if inertiaPropAt(t, res, "opportunities.0.next_follow_up_on") == nil {
		t.Fatal("expected opportunities.0.next_follow_up_on")
	}
}

func TestFollowUpsAreIsolatedPerFirm(t *testing.T) {
	env := seedFunnelEnv(t)
	foreignFirm := models.Firm{Name: "Outro", Slug: "outro-escritorio"}
	_ = model.Create(env.client.Context(), &foreignFirm)
	foreignAdmin := models.User{Name: "Foreign Admin", Email: "foreign-admin@example.com"}
	_ = model.Create(env.client.Context(), &foreignAdmin)
	profileID, _ := db.SelectOne[int64](env.client.Context(), "SELECT profile_id FROM firm_user WHERE firm_id = ? AND user_id = ?", env.firm.ID, env.admin.ID)
	_ = model.Create(env.client.Context(), &models.FirmUser{FirmID: foreignFirm.ID, UserID: foreignAdmin.ID, ProfileID: profileID, Active: true})
	_, _ = db.Exec(env.client.Context(), "INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES (?, 'Novo', 1, 'open')", foreignFirm.ID)
	_, foreignOpp := funnelIntake(t, env.client, foreignFirm.ID, foreignAdmin, "Outro escritório")
	foreignID := fuRowsOf(t, env.client, foreignFirm.ID, foreignOpp)[0].ID
	for _, action := range []string{"completion", "cancellation"} {
		env.client.ActingAs(&env.admin).PostJSON(fmt.Sprintf("%s/%d/%s", followUpsPage, foreignID, action), map[string]any{}).AssertNotFound()
	}
	res := tests.Visit(env.client.ActingAs(&env.admin)).Get(followUpsPage + "?responsible=all")
	assertPropLen(t, res, "follow_ups.data", 0)
	assertFUStatuses(t, fuRowsOf(t, env.client, foreignFirm.ID, foreignOpp), "pending", "")
}

func TestIntakeJustBeforeMidnightUsesTheSaoPauloDate(t *testing.T) {
	env := seedFunnelEnv(t)
	env.client.TravelTo(fuInstant(t, "2027-03-09T02:59:59Z"))
	_, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Pedido antes da meia-noite")
	rows := fuRowsOf(t, env.client, env.firm.ID, oppID)
	want := []date.Date{fuDate(t, "2027-03-10"), fuDate(t, "2027-03-15"), fuDate(t, "2027-03-23")}
	for i, w := range want {
		if rows[i].DueOn != w {
			t.Fatalf("row %d due_on = %s, want %s", i, rows[i].DueOn, w)
		}
	}
}

func TestSweepRollsBackATransitionWhenItsAuditInsertFails(t *testing.T) {
	env := seedFunnelEnv(t)
	contactID, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Lead para reprocessar")
	now := fuInstant(t, "2027-03-10T12:00:00Z")
	_, _ = db.Exec(env.client.Context(), "UPDATE follow_ups SET due_on = CASE WHEN sequence = 1 THEN DATE '2027-03-10' ELSE DATE '2027-03-11' END WHERE firm_id = ? AND opportunity_id = ?", env.firm.ID, oppID)
	assertAuditRollbackOnSweep(t, env, oppID, now, "follow_up.due")
	if got := fuRowsOf(t, env.client, env.firm.ID, oppID)[0].Status; got != "pending" {
		t.Fatalf("status after rollback = %q, want pending", got)
	}
	assertFUSweep(t, env.client, "2027-03-10T12:00:00Z", 1, 0)
	_ = model.Create(env.client.Context(), &models.LegalCase{FirmID: env.firm.ID, ContactID: &contactID, Title: "Caso", CaseType: "judicial", Status: "active", Currency: "BRL"})
	assertAuditRollbackOnSweep(t, env, oppID, now, "follow_up.cancelled")
	assertFUSweep(t, env.client, "2027-03-10T12:00:00Z", 0, 3)
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, oppID), "cancelled", "case_opened")
}

func assertAuditRollbackOnSweep(t *testing.T, env funnelEnv, _ int64, now time.Time, blockedAction string) {
	t.Helper()
	_, _ = db.Exec(env.client.Context(), fmt.Sprintf("ALTER TABLE activity_log ADD CONSTRAINT test_follow_up_audit CHECK (action <> '%s') NOT VALID", blockedAction))
	if _, err := crmfollowups.Sweep(env.client.Context(), now); err == nil {
		t.Fatalf("expected sweep error when %s audit insert fails", blockedAction)
	}
	_, _ = db.Exec(env.client.Context(), "ALTER TABLE activity_log DROP CONSTRAINT test_follow_up_audit")
}

func TestASweepSkipsWorkWhenAnotherConnectionHoldsItsLock(t *testing.T) {
	env := seedFunnelEnv(t)
	_, oppID := funnelIntake(t, env.client, env.firm.ID, env.admin, "Lead aguardando o job")
	_, _ = db.Exec(env.client.Context(), "UPDATE follow_ups SET due_on = DATE '2027-03-10' WHERE firm_id = ?", env.firm.ID)
	now := fuInstant(t, "2027-03-10T12:00:00Z")
	release := holdSweepLockOnOtherConn(t, env.client.Context())
	report, sweepErr := crmfollowups.Sweep(env.client.Context(), now)
	release()
	if sweepErr != nil || report.Due != 0 || report.Cancelled != 0 {
		t.Fatalf("expected skipped sweep, got %+v err=%v", report, sweepErr)
	}
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, oppID), "pending", "")
	assertFUSweep(t, env.client, "2027-03-10T12:00:00Z", 3, 0)
}

func holdSweepLockOnOtherConn(t *testing.T, ctx context.Context) func() {
	t.Helper()
	otherTx, err := db.From(ctx).Pool().BeginTx(ctx, nil)
	if err != nil {
		t.Fatal(err)
	}
	var acquired bool
	if err := otherTx.QueryRowContext(ctx, "SELECT pg_try_advisory_xact_lock($1)", crmfollowups.SweepLockKey).Scan(&acquired); err != nil || !acquired {
		t.Fatalf("failed to acquire advisory lock: %v %v", acquired, err)
	}
	return func() { _ = otherTx.Rollback() }
}

func TestCreatingOrUpdatingACaseCancelsFollowUpsForTheLinkedContact(t *testing.T) {
	env := seedFunnelEnv(t)
	firstContact, firstOpp := funnelIntake(t, env.client, env.firm.ID, env.admin, "Lead do novo caso")
	secondContact, secondOpp := funnelIntake(t, env.client, env.firm.ID, env.admin, "Lead do caso atualizado")
	caseForm := func(cid int64) map[string]any {
		return map[string]any{"title": "Acordo extrajudicial", "case_type": "extrajudicial", "status": "active", "subject": "Acordo", "contact_id": cid}
	}
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON("/erp/juridico/processos", caseForm(firstContact)).AssertStatus(302)
	c, _ := model.Query[models.LegalCase]().WhereEq("firm_id", env.firm.ID).WhereEq("title", "Acordo extrajudicial").First(env.client.Context())
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, firstOpp), "cancelled", "case_opened")
	assertFUStatuses(t, fuRowsOf(t, env.client, env.firm.ID, secondOpp), "pending", "")
	env.client.ActingAs(&env.admin).WithoutRedirects().PutJSON(fmt.Sprintf("/erp/juridico/cases/%d", c.ID), caseForm(secondContact)).AssertStatus(302)
	rows := fuRowsOf(t, env.client, env.firm.ID, secondOpp)
	assertFUStatuses(t, rows, "cancelled", "case_opened")
	env.client.AssertDatabaseHas("activity_log", map[string]any{"firm_id": env.firm.ID, "user_id": nil, "action": "follow_up.cancelled", "subject_id": rows[0].ID})
	tests.Visit(env.client.ActingAs(&env.admin)).Get(fmt.Sprintf("/erp/crm/contacts/%d", secondContact)).AssertProp("follow_ups.0.status", "cancelled").AssertProp("follow_ups.0.cancel_reason", nil)
}
