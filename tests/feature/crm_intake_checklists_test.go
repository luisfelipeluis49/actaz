package feature_test

import (
	"fmt"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const checklistTemplatesPath = "/erp/crm/checklist-templates"

type checklistSeeded struct {
	client       *laraveltest.Client
	firm         models.Firm
	admin        models.User
	collaborator models.User
}

func seedChecklistEnv(t *testing.T) checklistSeeded {
	t.Helper()
	client := tests.New(t).Seed()
	firm, err := model.Query[models.Firm]().WhereEq("slug", "gammaro-goncalves").First(client.Context())
	if err != nil {
		t.Fatal(err)
	}
	return checklistSeeded{
		client:       client,
		firm:         firm,
		admin:        userByEmail(t, client, "admin@gammarogoncalves.com.br"),
		collaborator: userByEmail(t, client, "colaborador@gammarogoncalves.com.br"),
	}
}

func userByEmail(t *testing.T, client *laraveltest.Client, email string) models.User {
	t.Helper()
	u, err := model.Query[models.User]().WhereEq("email", email).First(client.Context())
	if err != nil {
		t.Fatal(err)
	}
	return u
}

func checklistOpportunity(t *testing.T, client *laraveltest.Client, firmID int64, user models.User) (int64, int64) {
	t.Helper()
	client.ActingAs(&user).WithoutRedirects().
		PostJSON("/erp/crm/contacts", map[string]any{"name": "Pessoa de teste", "email": "intake@example.test"}).
		AssertRedirect("/erp/crm/contacts")
	row, err := db.SelectOne[struct {
		ContactID int64 `db:"contact_id"`
		ID        int64 `db:"id"`
	}](client.Context(), "SELECT contact_id, id FROM opportunities WHERE firm_id = ? ORDER BY id DESC LIMIT 1", firmID)
	if err != nil {
		t.Fatal(err)
	}
	return row.ContactID, row.ID
}

func checklistTemplateInput(firstLabel string) map[string]any {
	return map[string]any{
		"name": "Admissão", "practice_area": "civel",
		"items": []map[string]any{
			{"label": firstLabel, "kind": "documento", "required": true},
			{"label": "Confirmar cadastro", "kind": "tarefa", "required": false},
		},
	}
}

func createChecklistTemplate(t *testing.T, client *laraveltest.Client, firmID int64, admin models.User) int64 {
	t.Helper()
	client.ActingAs(&admin).WithoutRedirects().
		PostJSON(checklistTemplatesPath, checklistTemplateInput("Documento original")).
		AssertRedirect(checklistTemplatesPath)
	id, err := db.SelectOne[int64](client.Context(),
		"SELECT id FROM intake_checklist_templates WHERE firm_id = ? AND name = 'Admissão'", firmID)
	if err != nil {
		t.Fatal(err)
	}
	return id
}

func checklistApplyPath(opportunityID, templateID int64) string {
	return fmt.Sprintf("/erp/crm/opportunities/%d/checklists/%d", opportunityID, templateID)
}

func checklistItemPath(id int64) string {
	return fmt.Sprintf("/erp/crm/checklist-items/%d", id)
}

func firstChecklistItemID(t *testing.T, client *laraveltest.Client, firmID, opportunityID int64) int64 {
	t.Helper()
	id, err := db.SelectOne[int64](client.Context(), `SELECT item.id FROM intake_checklist_items AS item
		JOIN intake_checklists AS checklist ON checklist.firm_id = item.firm_id AND checklist.id = item.checklist_id
		WHERE item.firm_id = ? AND checklist.opportunity_id = ? ORDER BY item.id LIMIT 1`, firmID, opportunityID)
	if err != nil {
		t.Fatal(err)
	}
	return id
}

func TestIntakeChecklistsCopyTemplatesAndKeepPreviousVersions(t *testing.T) {
	t.Parallel()
	env := seedChecklistEnv(t)
	contactID, oppID := checklistOpportunity(t, env.client, env.firm.ID, env.admin)
	tmplID := createChecklistTemplate(t, env.client, env.firm.ID, env.admin)
	assertInvalidChecklistTemplateKind(t, env, tmplID)
	detail := fmt.Sprintf("/erp/crm/contacts/%d", contactID)
	apply := checklistApplyPath(oppID, tmplID)
	env.client.ActingAs(&env.collaborator).WithoutRedirects().PostJSON(apply, map[string]any{}).AssertRedirect(detail)
	env.client.ActingAs(&env.admin).WithoutRedirects().PatchJSON(
		fmt.Sprintf("%s/%d", checklistTemplatesPath, tmplID), checklistTemplateInput("Documento atualizado"),
	).AssertRedirect(checklistTemplatesPath)
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(apply, map[string]any{}).AssertRedirect(detail)
	assertChecklistVersionsRendered(t, env, detail, tmplID)
}

func assertInvalidChecklistTemplateKind(t *testing.T, env checklistSeeded, tmplID int64) {
	t.Helper()
	invalid := checklistTemplateInput("Documento atualizado")
	invalid["items"].([]map[string]any)[0]["kind"] = "assinatura"
	res := env.client.ActingAs(&env.admin).PatchJSON(fmt.Sprintf("%s/%d", checklistTemplatesPath, tmplID), invalid)
	res.AssertStatus(422).AssertSee(`"items.0.kind"`).AssertSee("Selecione um tipo de item válido.")
}

func assertChecklistVersionsRendered(t *testing.T, env checklistSeeded, detail string, tmplID int64) {
	t.Helper()
	res := tests.Visit(env.client.ActingAs(&env.collaborator)).Get(detail)
	tests.AssertInertia(t, res, "Erp/Crm/ContactDetail", map[string]any{
		"checklists.0.items.0.label":    "Documento original",
		"checklists.0.items.0.required": true,
		"checklists.0.items.1.kind":     "tarefa",
		"checklists.1.items.0.label":    "Documento atualizado",
	})
	env.client.AssertDatabaseHas("activity_log", db.Values{"firm_id": env.firm.ID, "action": "intake_checklist.applied"})
	env.client.AssertDatabaseHas("activity_log", db.Values{"firm_id": env.firm.ID, "action": "intake_checklist_template.updated", "subject_id": tmplID})
}

func TestIntakeChecklistStatusAndRuleSixPermissions(t *testing.T) {
	t.Parallel()
	env := seedChecklistEnv(t)
	contactID, oppID := checklistOpportunity(t, env.client, env.firm.ID, env.admin)
	tmplID := createChecklistTemplate(t, env.client, env.firm.ID, env.admin)
	assertCollaboratorTemplateDenied(t, env, tmplID)
	detail := fmt.Sprintf("/erp/crm/contacts/%d", contactID)
	env.client.ActingAs(&env.collaborator).WithoutRedirects().PostJSON(checklistApplyPath(oppID, tmplID), map[string]any{}).AssertRedirect(detail)
	itemID := firstChecklistItemID(t, env.client, env.firm.ID, oppID)
	assertInvalidChecklistStatuses(t, env, itemID)
	assertValidChecklistStatusTransitions(t, env, itemID, detail)
	assertChecklistWaiverAudit(t, env, itemID, "Item substituído")
}

func assertCollaboratorTemplateDenied(t *testing.T, env checklistSeeded, tmplID int64) {
	t.Helper()
	c := env.client.ActingAs(&env.collaborator)
	tests.AssertForbidden(t, c.Get(checklistTemplatesPath))
	tests.AssertForbidden(t, c.PostJSON(checklistTemplatesPath, checklistTemplateInput("Novo")))
	tests.AssertForbidden(t, c.PatchJSON(fmt.Sprintf("%s/%d", checklistTemplatesPath, tmplID), checklistTemplateInput("Edição")))
}

func assertInvalidChecklistStatuses(t *testing.T, env checklistSeeded, itemID int64) {
	t.Helper()
	path := checklistItemPath(itemID)
	bad := []map[string]any{
		{"status": "dispensado"},
		{"status": "dispensado", "waiver_reason": "   "},
		{"status": "dispensado", "waiver_reason": strings.Repeat("a", 161)},
		{"status": "recebido", "waiver_reason": "Sem justificativa"},
		{"status": "inventado"},
	}
	for _, body := range bad {
		env.client.ActingAs(&env.collaborator).PatchJSON(path, body).AssertStatus(422)
	}
}

func assertValidChecklistStatusTransitions(t *testing.T, env checklistSeeded, itemID int64, detail string) {
	t.Helper()
	memberID, _ := db.SelectOne[int64](env.client.Context(),
		"SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ? AND active", env.firm.ID, env.collaborator.ID)
	reason := "Item substituído"
	steps := []struct {
		status string
		reason *string
	}{{"recebido", nil}, {"dispensado", &reason}, {"pendente", nil}}
	for _, step := range steps {
		env.client.ActingAs(&env.collaborator).WithoutRedirects().
			PatchJSON(checklistItemPath(itemID), map[string]any{"status": step.status, "waiver_reason": step.reason}).
			AssertRedirect(detail)
		env.client.AssertDatabaseHas("intake_checklist_items", db.Values{
			"firm_id": env.firm.ID, "id": itemID, "status": step.status, "status_member_id": memberID,
		})
	}
}

func assertChecklistWaiverAudit(t *testing.T, env checklistSeeded, itemID int64, waiverReason string) {
	t.Helper()
	checklistID, _ := db.SelectOne[int64](env.client.Context(),
		"SELECT checklist_id FROM intake_checklist_items WHERE firm_id = ? AND id = ?", env.firm.ID, itemID)
	logs, err := db.Select[models.ActivityLog](env.client.Context(), `SELECT id, firm_id, user_id, action, subject_type, subject_id, metadata, created_at
		FROM activity_log WHERE firm_id = ? AND action = 'intake_checklist_item.status_changed'
		AND subject_type = 'IntakeChecklistItem' AND subject_id = ? ORDER BY id ASC`, env.firm.ID, itemID)
	if err != nil || len(logs) != 3 {
		t.Fatalf("activity count=%d err=%v", len(logs), err)
	}
	waiver := logs[1].Metadata.V
	if waiver["checklist_id"] != float64(checklistID) || waiver["from_status"] != "recebido" || waiver["to_status"] != "dispensado" {
		t.Fatalf("unexpected waiver metadata: %#v", waiver)
	}
	if _, leaked := waiver["waiver_reason"]; leaked || waiver["reason"] == waiverReason {
		t.Fatalf("waiver reason leaked into metadata: %#v", waiver)
	}
}

func TestIntakeChecklistsScopeRouteIdsBeforeValidation(t *testing.T) {
	t.Parallel()
	env := seedChecklistEnv(t)
	foreignFirm := tests.FirmIn(t, env.client)
	foreignAdmin := foreignFirm.Admin()
	_, localOpp := checklistOpportunity(t, env.client, env.firm.ID, env.admin)
	foreignContact, foreignOpp := checklistOpportunity(t, env.client, foreignFirm.Model.ID, foreignAdmin.User)
	localTmpl := createChecklistTemplate(t, env.client, env.firm.ID, env.admin)
	foreignTmpl := createChecklistTemplate(t, env.client, foreignFirm.Model.ID, foreignAdmin.User)
	env.client.ActingAs(&foreignAdmin.User).WithoutRedirects().
		PostJSON(checklistApplyPath(foreignOpp, foreignTmpl), map[string]any{}).
		AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", foreignContact))
	assertChecklistIDORNotFound(t, env, localOpp, foreignOpp, localTmpl, foreignTmpl, foreignFirm.Model.ID)
	assertSeededTemplateCount(t, env)
}

func assertChecklistIDORNotFound(t *testing.T, env checklistSeeded, localOpp, foreignOpp, localTmpl, foreignTmpl, foreignFirmID int64) {
	t.Helper()
	foreignItem := firstChecklistItemID(t, env.client, foreignFirmID, foreignOpp)
	collab := env.client.ActingAs(&env.collaborator)
	collab.PostJSON(checklistApplyPath(localOpp, foreignTmpl), map[string]any{}).AssertNotFound()
	collab.PostJSON(checklistApplyPath(foreignOpp, localTmpl), map[string]any{}).AssertNotFound()
	collab.PatchJSON(checklistItemPath(foreignItem), map[string]any{}).AssertNotFound()
	env.client.ActingAs(&env.admin).PatchJSON(fmt.Sprintf("%s/%d", checklistTemplatesPath, foreignTmpl), map[string]any{}).AssertNotFound()
}

func assertSeededTemplateCount(t *testing.T, env checklistSeeded) {
	t.Helper()
	res := tests.Visit(env.client.ActingAs(&env.admin)).Get(checklistTemplatesPath)
	tests.AssertInertia(t, res, "Erp/Crm/ChecklistTemplates", map[string]any{})
	res.AssertInertiaMatches(func(props *webtest.JSON) {
		props.Count("templates", 3).Missing("templates.0.firm_id").Etc()
	})
}

func TestIntakeChecklistWarnsOnWinWithoutBlockingConversion(t *testing.T) {
	t.Parallel()
	env := seedChecklistEnv(t)
	contactID, oppID := checklistOpportunity(t, env.client, env.firm.ID, env.admin)
	tmplID := createChecklistTemplate(t, env.client, env.firm.ID, env.admin)
	env.client.ActingAs(&env.admin).WithoutRedirects().PostJSON(checklistApplyPath(oppID, tmplID), map[string]any{}).AssertRedirectContains("/erp/crm/contacts")
	tests.Visit(env.client.ActingAs(&env.admin)).Get("/erp/crm/funil").
		AssertProp("opportunities.0.required_checklist_pending_count", float64(1))
	wonStage, _ := db.SelectOne[int64](env.client.Context(),
		"SELECT id FROM funnel_stages WHERE firm_id = ? AND kind = 'won'", env.firm.ID)
	res := env.client.ActingAs(&env.admin).PatchJSON(fmt.Sprintf("/erp/crm/funil/oportunidades/%d/etapa", oppID), map[string]any{"stage_id": wonStage})
	res.AssertOK().AssertFlash("intake_pending_items.0.label", "Documento original").AssertFlashMissing("intake_pending_items.1")
	env.client.AssertDatabaseHas("opportunities", db.Values{"id": oppID, "firm_id": env.firm.ID, "status": "won"})
	env.client.AssertDatabaseHas("contacts", db.Values{"id": contactID, "firm_id": env.firm.ID, "contact_type": "client"})
}
