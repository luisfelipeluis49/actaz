package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const funnelBoardPath = "/erp/crm/funil"

type funnelEnv struct {
	client       *laraveltest.Client
	firm         models.Firm
	admin        models.User
	collaborator models.User
}

func seedFunnelEnv(t *testing.T) funnelEnv {
	t.Helper()
	client := tests.New(t).Seed()
	firm, err := model.Query[models.Firm]().WhereEq("slug", "gammaro-goncalves").First(client.Context())
	if err != nil {
		t.Fatal(err)
	}
	return funnelEnv{
		client:       client,
		firm:         firm,
		admin:        userByEmail(t, client, "admin@gammarogoncalves.com.br"),
		collaborator: userByEmail(t, client, "colaborador@gammarogoncalves.com.br"),
	}
}

func funnelStageID(t *testing.T, client *laraveltest.Client, firmID int64, name string) int64 {
	t.Helper()
	id, err := db.SelectOne[int64](client.Context(),
		"SELECT id FROM funnel_stages WHERE firm_id = ? AND name = ?", firmID, name)
	if err != nil {
		t.Fatal(err)
	}
	return id
}

func funnelIntake(t *testing.T, client *laraveltest.Client, firmID int64, user models.User, name string) (int64, int64) {
	t.Helper()
	client.ActingAs(&user).WithoutRedirects().
		PostJSON("/erp/crm/contacts", map[string]any{"name": name}).
		AssertRedirect("/erp/crm/contacts")
	contact, err := model.Query[models.Contact]().WhereEq("firm_id", firmID).WhereEq("name", name).First(client.Context())
	if err != nil {
		t.Fatal(err)
	}
	oppID, err := db.SelectOne[int64](client.Context(),
		"SELECT id FROM opportunities WHERE firm_id = ? AND contact_id = ?", firmID, contact.ID)
	if err != nil {
		t.Fatal(err)
	}
	return contact.ID, oppID
}

func funnelIntakeWithConsent(t *testing.T, client *laraveltest.Client, firmID int64, user models.User, name string) (int64, int64) {
	t.Helper()
	client.ActingAs(&user).WithoutRedirects().PostJSON("/erp/crm/contacts", map[string]any{
		"name": name, "subject": "Consulta", "description": "Descrição",
		"channel": "telefone", "service_sensitive_data": true, "consent_text_version": "2026-12-04.v1",
	}).AssertRedirect("/erp/crm/contacts")
	contact, err := model.Query[models.Contact]().WhereEq("firm_id", firmID).WhereEq("name", name).First(client.Context())
	if err != nil {
		t.Fatal(err)
	}
	oppID, _ := db.SelectOne[int64](client.Context(),
		"SELECT id FROM opportunities WHERE firm_id = ? AND contact_id = ?", firmID, contact.ID)
	return contact.ID, oppID
}

func moveFunnelCard(t *testing.T, client *laraveltest.Client, user models.User, oppID, stageID int64, reason *string) {
	t.Helper()
	body := map[string]any{"stage_id": stageID}
	if reason != nil {
		body["loss_reason"] = *reason
	}
	client.ActingAs(&user).WithoutRedirects().
		PatchJSON(fmt.Sprintf("%s/oportunidades/%d/etapa", funnelBoardPath, oppID), body).
		AssertRedirect(funnelBoardPath)
}

func revokeSensitiveConsent(t *testing.T, client *laraveltest.Client, user models.User, contactID int64) {
	t.Helper()
	client.ActingAs(&user).WithoutRedirects().
		DeleteJSON(fmt.Sprintf("/erp/crm/contacts/%d/consents/service_sensitive_data", contactID)).
		AssertRedirectContains("/erp/crm/contacts/")
}

func grantProfilePermission(t *testing.T, client *laraveltest.Client, firmID, userID int64, key string) int64 {
	t.Helper()
	memberID, _ := db.SelectOne[int64](client.Context(),
		"SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ? AND active", firmID, userID)
	profileID, _ := db.SelectOne[int64](client.Context(),
		"SELECT profile_id FROM firm_user WHERE id = ?", memberID)
	perm, err := model.Query[models.Permission]().WhereEq("key", key).First(client.Context())
	if err != nil {
		t.Fatal(err)
	}
	tests.Insert(t, client, &models.ProfilePermission{ProfileID: profileID, PermissionID: perm.ID})
	return memberID
}
