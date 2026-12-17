package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/tests"
)

func suspendForm(revision int64, reason string) map[string]any {
	return map[string]any{"revision": revision, "reason": reason}
}

// openAgentRun gives the user a session row, a remember token and a queued run.
func openAgentRun(t *testing.T, firm *tests.Firm, userID int64) int64 {
	t.Helper()

	ctx := firm.Client.Context()
	_, err := db.Exec(ctx, `INSERT INTO sessions (id, user_id, payload, last_activity) VALUES (?, ?, 'payload', now())`,
		fmt.Sprintf("sess-%d", userID), userID)
	fatal2(t, err)
	_, err = db.Exec(ctx, `UPDATE users SET remember_token = 'rem-tok-1' WHERE id = ?`, userID)
	fatal2(t, err)

	session, err := db.SelectOne[int64](ctx, `INSERT INTO agent_sessions (firm_id, user_id, title_encrypted)
		VALUES (?, ?, 'Sessão') RETURNING id`, firm.Model.ID, userID)
	fatal2(t, err)
	run, err := db.SelectOne[int64](ctx, `INSERT INTO agent_runs (firm_id, session_id, user_id, status, prompt_encrypted, token_budget)
		VALUES (?, ?, ?, 'queued', 'Prompt', 1000) RETURNING id`, firm.Model.ID, session, userID)
	fatal2(t, err)

	return run
}

func assertAccessRevoked(t *testing.T, firm *tests.Firm, userID, runID int64) {
	t.Helper()

	ctx := firm.Client.Context()
	if n, _ := db.SelectOne[int64](ctx, `SELECT COUNT(*) FROM sessions WHERE user_id = ?`, userID); n != 0 {
		t.Fatalf("sessions left: %d", n)
	}
	if n, _ := db.SelectOne[int64](ctx, `SELECT COUNT(*) FROM users WHERE id = ? AND remember_token IS NOT NULL`, userID); n != 0 {
		t.Fatal("the remember token survived")
	}

	firm.Client.AssertDatabaseHas("agent_runs", db.Values{"id": runID, "status": "cancelled", "error_code": "member_revoked"})
}

func TestSuspendReactivateLastAdminSelfAndInstantRevocation(t *testing.T) {
	t.Parallel()

	firm, other := tests.TwoFirms(t)
	admin, lawyer := firm.Admin(), firm.Lawyer()

	admin.Client().PostJSON(fmt.Sprintf("/adm/users/%d/suspender", admin.Membership.ID),
		suspendForm(admin.Membership.Revision, "Teste")).AssertInvalid("member")

	assertSuspension(t, other, other.Admin(), other.Staff(), team.MsgLastAdmin)

	runID := openAgentRun(t, firm, lawyer.User.ID)
	suspendAndReactivate(t, firm, admin, lawyer, runID)
}

// assertSuspension has the actor suspend the target and expects the refusal ("" for none).
func assertSuspension(t *testing.T, firm *tests.Firm, target, actor *tests.Member, want string) {
	t.Helper()

	refusal, err := team.Suspend(firm.Client.Context(), team.Change{
		FirmID: firm.Model.ID, MemberID: target.Membership.ID, ActorUserID: actor.User.ID,
		Revision: target.Membership.Revision, Reason: "Saída",
	})
	if err != nil || refusal != want {
		t.Fatalf("suspension: refusal %q, want %q, err %v", refusal, want, err)
	}
}

func suspendAndReactivate(t *testing.T, firm *tests.Firm, admin, lawyer *tests.Member, runID int64) {
	t.Helper()

	path := fmt.Sprintf("/adm/users/%d/suspender", lawyer.Membership.ID)
	admin.Client().PostJSON(path, suspendForm(lawyer.Membership.Revision, "Afastamento temporário")).AssertRedirect("/adm/users")

	after := membership(t, firm, lawyer.User.ID)
	if after.Status != models.MemberSuspended || after.Active {
		t.Fatalf("suspended membership = %+v", after)
	}
	assertAccessRevoked(t, firm, lawyer.User.ID, runID)

	lawyer.Client().Get("/erp").AssertForbidden()
	firm.Guest().Post("/login", login(lawyer.User.Email, tests.Password)).AssertInvalid("email")

	admin.Client().PostJSON(fmt.Sprintf("/adm/users/%d/reativar", after.ID), map[string]any{"revision": after.Revision}).
		AssertRedirect("/adm/users")
	lawyer.Client().Get("/erp").AssertOK()
}

func TestLastAdminDemotionSequentialLockAndRequiredRevision(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	sole := firm.Admin()
	collab := profileIDOf(t, firm, tests.Collaborator)
	path := fmt.Sprintf("/adm/users/%d", sole.Membership.ID)

	sole.Client().Patch(path, revisionlessForm(collab)).AssertInvalid("revision")
	sole.Client().Patch(path, profileForm(collab, sole.Membership.Revision)).AssertInvalid("member")

	second := firm.Admin()
	assertSuspension(t, firm, sole, second, "")
	assertSuspension(t, firm, second, firm.Staff(), team.MsgLastAdmin)
}

// joinFirm makes the user an active member of a second firm, with a session row.
func joinFirm(t *testing.T, firm *tests.Firm, user *tests.Member) {
	t.Helper()

	ctx := firm.Client.Context()
	_, err := db.Exec(ctx, `INSERT INTO firm_user (firm_id, user_id, profile_id, active, status, created_at, updated_at)
		VALUES (?, ?, ?, true, 'ativo', now(), now())`, firm.Model.ID, user.User.ID, profileIDOf(t, firm, tests.AutonomousLawyer))
	fatal2(t, err)
	_, err = db.Exec(ctx, `INSERT INTO sessions (id, user_id, payload, last_activity) VALUES ('sess-multi-b', ?, 'payload', now())`, user.User.ID)
	fatal2(t, err)
}

func TestMultiFirmRevocationInBothDirections(t *testing.T) {
	t.Parallel()

	mine, other := tests.TwoFirms(t)
	admin, lawyer := mine.Admin(), mine.Lawyer()
	ctx := mine.Client.Context()

	joinFirm(t, other, lawyer)

	admin.Client().PostJSON(fmt.Sprintf("/adm/users/%d/suspender", lawyer.Membership.ID), suspendForm(lawyer.Membership.Revision, "Suspenso em A")).
		AssertRedirect("/adm/users")

	if n, _ := db.SelectOne[int64](ctx, `SELECT COUNT(*) FROM sessions WHERE user_id = ?`, lawyer.User.ID); n != 1 {
		t.Fatalf("sessions = %d, the user is still active in another firm", n)
	}

	asOther := mine.Client.ActingAs(&lawyer.User).WithSession(map[string]any{tenancy.SessionFirmID: other.Model.ID})
	asOther.Get("/erp").AssertOK()
	lawyer.Client().Get("/erp").AssertForbidden()
}
