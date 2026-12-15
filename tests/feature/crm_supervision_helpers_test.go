package feature_test

import (
	"encoding/json"
	"fmt"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

type supDemo struct {
	env          funnelEnv
	lawyer       models.User
	assistant    models.User
	supervisorID int64
	assistantID  int64
	profileID    int64
}

func seedSupDemo(t *testing.T) supDemo {
	t.Helper()
	env := seedFunnelEnv(t)
	lawyer := userByEmail(t, env.client, "autonomo@gammarogoncalves.com.br")
	assistant, assistantID := seedSupervisedMember(t, env.client, env.firm.ID)
	m, err := model.Query[models.FirmUser]().WhereEq("firm_id", env.firm.ID).WhereEq("id", assistantID).First(env.client.Context())
	if err != nil {
		t.Fatalf("load assistant membership: %v", err)
	}

	return supDemo{
		env: env, lawyer: lawyer, assistant: assistant,
		supervisorID: *m.SupervisorMembershipID, assistantID: assistantID, profileID: m.ProfileID,
	}
}

func (d supDemo) memberID(t *testing.T, userID int64) int64 {
	t.Helper()
	id, err := db.SelectOne[int64](d.env.client.Context(),
		"SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ?", d.env.firm.ID, userID)
	if err != nil {
		t.Fatalf("memberID(%d): %v", userID, err)
	}

	return id
}

func (d supDemo) createOpp(t *testing.T) (int64, int64) {
	t.Helper()
	d.env.client.ActingAs(&d.env.admin).WithoutRedirects().PostJSON("/erp/crm/contacts", map[string]any{
		"name": "Contato de teste", "subject": "Assunto restrito",
	}).AssertRedirect("/erp/crm/contacts")
	cid, _ := db.SelectOne[int64](d.env.client.Context(),
		"SELECT id FROM contacts WHERE firm_id = ? ORDER BY id DESC LIMIT 1", d.env.firm.ID)
	oid, _ := db.SelectOne[int64](d.env.client.Context(),
		"UPDATE opportunities SET responsible_member_id = ? WHERE firm_id = ? AND contact_id = ? RETURNING id",
		d.supervisorID, d.env.firm.ID, cid)

	return cid, oid
}

func (d supDemo) assign(t *testing.T, oppID int64) {
	t.Helper()
	d.env.client.ActingAs(&d.lawyer).WithoutRedirects().PutJSON(
		fmt.Sprintf("/erp/crm/oportunidades/%d/assistente", oppID),
		map[string]any{"assistant_membership_id": d.assistantID},
	).AssertRedirectContains("/erp/crm/contacts/")
}

func (d supDemo) supervisedPeer(t *testing.T) models.User {
	t.Helper()
	ctx := d.env.client.Context()
	u, err := db.SelectOne[models.User](ctx,
		"INSERT INTO users (name, email, password, created_at, updated_at) VALUES ('Peer', 'peer@example.test', 'x', now(), now()) RETURNING *")
	if err != nil {
		t.Fatalf("create peer user: %v", err)
	}
	_, err = db.Exec(ctx,
		`INSERT INTO firm_user (firm_id, user_id, profile_id, active, supervision_kind, supervisor_membership_id, created_at, updated_at)
		 VALUES (?, ?, ?, true, 'advogado_supervisionado', ?, now(), now())`,
		d.env.firm.ID, u.ID, d.profileID, d.supervisorID)
	if err != nil {
		t.Fatalf("create supervised peer: %v", err)
	}

	return u
}

func (d supDemo) stageID(t *testing.T, name string) int64 {
	t.Helper()
	id, err := db.SelectOne[int64](d.env.client.Context(),
		"SELECT id FROM funnel_stages WHERE firm_id = ? AND name = ?", d.env.firm.ID, name)
	if err != nil {
		t.Fatalf("stage %q: %v", name, err)
	}

	return id
}

func assertLastActivity(t *testing.T, client *laraveltest.Client, firmID int64, action string, subjectID int64, want string) {
	t.Helper()
	raw, err := db.SelectOne[string](client.Context(),
		`SELECT metadata::text FROM activity_log
		 WHERE firm_id = ? AND action = ? AND subject_id = ? ORDER BY id DESC LIMIT 1`,
		firmID, action, subjectID)
	if err != nil {
		t.Fatalf("lastActivity(%s, %d): %v", action, subjectID, err)
	}
	var gotVal, wantVal any
	_ = json.Unmarshal([]byte(raw), &gotVal)
	_ = json.Unmarshal([]byte(want), &wantVal)
	gotB, _ := json.Marshal(gotVal)
	wantB, _ := json.Marshal(wantVal)
	if string(gotB) != string(wantB) {
		t.Fatalf("activity %s metadata = %s, want %s", action, gotB, wantB)
	}
}

func assertSupervisionCleared(t *testing.T, client *laraveltest.Client, firmID, assistantID, oppID int64) {
	t.Helper()
	client.AssertDatabaseHas("firm_user", db.Values{"firm_id": firmID, "id": assistantID, "supervisor_membership_id": nil})
	client.AssertDatabaseHas("opportunities", db.Values{"firm_id": firmID, "id": oppID, "assistant_membership_id": nil})
}

func assertAssistantMovedAndBlockedStages(t *testing.T, d supDemo, oppID int64) {
	t.Helper()
	movePath := fmt.Sprintf("/erp/crm/funil/oportunidades/%d/etapa", oppID)
	for _, tc := range []struct {
		name    string
		allowed bool
	}{{"Proposta enviada", true}, {"Ganho", false}, {"Perdido", false}} {
		res := d.env.client.ActingAs(&d.assistant).WithoutRedirects().PatchJSON(movePath, map[string]any{
			"stage_id": d.stageID(t, tc.name),
		})
		if tc.allowed {
			res.AssertRedirectContains("/erp/crm/funil")
		} else {
			tests.AssertForbidden(t, res)
		}
	}
}

func assertAssistantReservedPostsForbidden(t *testing.T, d supDemo, contactID, oppID int64) {
	t.Helper()
	base := fmt.Sprintf("/erp/crm/oportunidades/%d", oppID)
	for _, path := range []string{
		base + "/propostas",
		base + "/propostas/calculo",
		fmt.Sprintf("/erp/crm/funil/oportunidades/%d/liberacoes-de-conflito", oppID),
		fmt.Sprintf("/erp/crm/contatos/%d/eliminacao", contactID),
		fmt.Sprintf("/erp/crm/contatos/%d/mesclar", contactID),
	} {
		tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PostJSON(path, map[string]any{}))
	}
	tests.AssertForbidden(t, d.env.client.ActingAs(&d.assistant).PutJSON(base+"/assistente", map[string]any{
		"assistant_membership_id": nil,
	}))
}
