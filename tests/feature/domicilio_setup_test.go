package feature_test

import (
	"fmt"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/jobs"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/domicilioapi"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestGuestsAndMembersWithoutThePermissionAreKeptOut(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	w.firmA.Client.WithoutRedirects().Get(domPath).AssertRedirect("/login")
	tests.AssertForbidden(t, w.as(w.collaborator).Get(domPath))
	tests.AssertForbidden(t, w.as(w.collaborator).PutJSON(domPath+"/comunicacoes/999999", map[string]any{"legal_case_id": 1}))
	tests.AssertForbidden(t, w.as(w.collaborator).PostJSON(domPath+"/comunicacoes/999999/tarefa", map[string]any{}))
	w.as(w.supervised).Get(domPath).AssertInertia("Erp/Law/Domicilio/Index").AssertProp("can_manage", false)
	tests.AssertForbidden(t, w.as(w.supervised).PutJSON(fmt.Sprintf("%s/%d/monitoramento", domPath, w.client.ID), map[string]any{"enabled": false}))
}

func TestAnotherFirmGets404ForEveryClientAndCommunication(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	w.travelTo("2027-03-08T15:00:00Z")
	w.fake.SetItems([]map[string]any{domItem("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)})
	w.sync(domDate(2027, 3, 8))
	c := w.comm("C-1")
	clientURL, commURL := fmt.Sprintf("%s/%d", domPath, w.client.ID), fmt.Sprintf("%s/comunicacoes/%d", domPath, c.ID)

	w.as(w.adminB).Get(clientURL).AssertNotFound()
	w.as(w.adminB).PutJSON(clientURL+"/credenciais", map[string]any{"client_id": "x", "client_secret": "y"}).AssertNotFound()
	w.as(w.adminB).Delete(clientURL + "/credenciais").AssertNotFound()
	w.as(w.adminB).Get(commURL).AssertNotFound()
	w.as(w.adminB).PostJSON(commURL+"/abertura", map[string]any{"confirmed": true}).AssertNotFound()
	w.as(w.adminB).Get(domPath).AssertInertia("Erp/Law/Domicilio/Index").AssertPropMissing("clients.0").AssertPropMissing("communications.0")
	if w.fake.Openings() != 0 {
		t.Fatalf("openings = %d", w.fake.Openings())
	}
}

func TestMonitoringNeedsTheCompleteChecklist(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	contact := w.firmA.Contact(func(c *models.Contact) { c.ContactType = "client" })
	w.as(w.admin).PostJSON(domPath, map[string]any{"contact_id": contact.ID, "cnpj": "11.222.333/0001-80", "legal_name": "Nova Empresa S.A.", "legal_nature": "private"}).AssertInvalid("cnpj")
	wantDomRedirect(t, w.as(w.admin).PostJSON(domPath, map[string]any{"contact_id": contact.ID, "cnpj": "11.444.777/0001-61", "legal_name": "Nova Empresa S.A.", "legal_nature": "private"}))

	client, err := model.Query[models.DomicilioClient]().WhereEq("cnpj", "11444777000161").First(w.firmA.Client.Context())
	if err != nil || client.MonitoringEnabled {
		t.Fatalf("client = %+v, err = %v", client, err)
	}
	completeChecklistAndEnableMonitoring(t, w, client.ID)
}

func completeChecklistAndEnableMonitoring(t *testing.T, w domicilioWorld, clientID int64) {
	t.Helper()
	path := fmt.Sprintf("%s/%d", domPath, clientID)
	w.as(w.admin).PutJSON(path+"/monitoramento", map[string]any{"enabled": true}).AssertInvalid("enabled")
	for _, pair := range []struct{ item, signedBy string }{{"representation", ""}, {"authorization", "Sócio"}, {"dpa", ""}} {
		body := map[string]any{"item": pair.item, "on": "2026-11-05", "reference": "Documento 1"}
		if pair.signedBy != "" {
			body["signed_by"] = pair.signedBy
		}
		wantDomRedirect(t, w.as(w.admin).PutJSON(path+"/checklist", body))
	}
	w.as(w.admin).PutJSON(path+"/checklist", map[string]any{"item": "authorization", "on": "2026-11-05", "reference": "Documento 1"}).AssertInvalid("signed_by")
	assertRepCredsAndMonitoringToggle(t, w, path, clientID)
}

func assertRepCredsAndMonitoringToggle(t *testing.T, w domicilioWorld, path string, clientID int64) {
	t.Helper()
	w.as(w.admin).PostJSON(path+"/representantes", map[string]any{"user_id": w.autonomous.User.ID, "cpf": "529.982.247-24"}).AssertInvalid("cpf")
	wantDomRedirect(t, w.as(w.admin).PostJSON(path+"/representantes", map[string]any{"user_id": w.autonomous.User.ID, "cpf": "529.982.247-25"}))
	wantDomRedirect(t, w.as(w.admin).PutJSON(path+"/credenciais", map[string]any{"client_id": "cliente-api", "client_secret": domSecret}))
	wantDomRedirect(t, w.as(w.admin).PutJSON(path+"/monitoramento", map[string]any{"enabled": true}))
	if c, _ := models.FindDomicilioClientForFirm(w.firmA.Client.Context(), w.firmA.Model.ID, clientID); !c.MonitoringEnabled {
		t.Fatal("expected monitoring enabled")
	}
	wantDomRedirect(t, w.as(w.admin).PutJSON(path+"/checklist", map[string]any{"item": "dpa"}))
	if c, _ := models.FindDomicilioClientForFirm(w.firmA.Client.Context(), w.firmA.Model.ID, clientID); c.MonitoringEnabled {
		t.Fatal("clearing DPA should disable monitoring")
	}
	assertAdminActivityLogged(t, w, clientID)
}

func assertAdminActivityLogged(t testing.TB, w domicilioWorld, clientID int64) {
	t.Helper()
	for _, action := range []string{"domicilio.admin.checklist_updated", "domicilio.admin.monitoring_changed"} {
		n, err := model.Query[models.ActivityLog]().WhereEq("action", action).WhereEq("subject_id", clientID).Count(w.firmA.Client.Context())
		if err != nil || n == 0 {
			t.Fatalf("missing log %q for %d (err=%v)", action, clientID, err)
		}
	}
}

func TestCredentialsAreNeverShownAndRevokingDeletesThem(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	ctx := w.firmA.Client.Context()
	path := fmt.Sprintf("%s/%d", domPath, w.client.ID)
	res := w.as(w.admin).Get(path).AssertInertia("Erp/Law/Domicilio/Show").AssertProp("credential.present", true).AssertProp("representatives.0.cpf", "***.***.***-25")
	for _, secret := range []string{domSecret, domCPF, "529.982.247-25"} {
		if strings.Contains(res.Body, secret) {
			t.Fatalf("secret %q leaked into Show response", secret)
		}
	}
	assertTableLacks(t, ctx, "SELECT coalesce(string_agg(secret, ' | '), '') AS v FROM domicilio_credentials", domSecret)
	assertTableLacks(t, ctx, "SELECT coalesce(string_agg(cpf, ' | '), '') AS v FROM domicilio_representatives", domCPF)
	assertConnectionTestAndRevoke(t, w, path)
}

func assertConnectionTestAndRevoke(t *testing.T, w domicilioWorld, path string) {
	t.Helper()
	ctx := w.firmA.Client.Context()
	wantDomRedirect(t, w.as(w.admin).Post(path+"/teste-conexao", nil))
	cred, err := models.CredentialForClient(ctx, w.firmA.Model.ID, w.client.ID)
	if err != nil || cred == nil || cred.TestOK == nil || !*cred.TestOK || cred.TenantID == nil {
		t.Fatalf("credential after test = %+v, err = %v", cred, err)
	}
	calls := w.fake.Calls()
	if len(calls) != 1 || calls[0] != (domicilioapi.FakeCall{Kind: domicilioapi.CallWhoami, OnBehalfOf: domCPF}) {
		t.Fatalf("calls = %+v", calls)
	}
	wantDomRedirect(t, w.as(w.admin).Delete(path+"/credenciais"))
	assertDBCount(t, ctx, "domicilio_credentials", 0)
	if c, _ := models.FindDomicilioClientForFirm(ctx, w.firmA.Model.ID, w.client.ID); c.MonitoringEnabled {
		t.Fatal("revoking credentials must stop monitoring")
	}
	assertTableLacks(t, ctx, "SELECT coalesce(string_agg(metadata::text, ' | '), '') AS v FROM activity_log WHERE action LIKE 'domicilio.%'", domSecret)
	_ = db.Exec
}

func TestEndingTheContractDeletesTheCredentialsAtOnce(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	ctx := w.firmA.Client.Context()
	wantDomRedirect(t, w.as(w.admin).PutJSON(fmt.Sprintf("%s/%d", domPath, w.client.ID), map[string]any{
		"legal_name": w.client.LegalName, "legal_nature": "private", "contract_ended_on": "2027-02-01",
	}))
	assertDBCount(t, ctx, "domicilio_credentials", 0)
	c, err := models.FindDomicilioClientForFirm(ctx, w.firmA.Model.ID, w.client.ID)
	if err != nil || c.MonitoringEnabled || c.ChecklistComplete() {
		t.Fatalf("client after contract end = %+v, err = %v", c, err)
	}
}

func TestTheJobIsOffByDefault(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	w.fake.SetItems([]map[string]any{domItem("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)})
	if err := (jobs.SyncDomicilio{}).Handle(w.firmA.Client.Context()); err != nil {
		t.Fatal(err)
	}
	if len(w.fake.Calls()) != 0 {
		t.Fatalf("expected 0 calls when disabled, got %+v", w.fake.Calls())
	}
	assertDBCount(t, w.firmA.Client.Context(), "domicilio_communications", 0)
}
