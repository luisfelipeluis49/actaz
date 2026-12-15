package feature_test

import (
	"fmt"
	"net/url"
	"strings"
	"testing"

	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	wfPast            = "2026-01-10T10:30"
	wfFuture          = "2099-01-10T10:30"
	wfProtocol        = "PJE-2026-000123"
	wfPDFMarker       = "COMPROVANTE-SINTETICO-29"
	wfSealedTitleText = "Guarda do menor Joaquim"
)

type workflowWorld struct {
	firmA        *tests.Firm
	admin        *tests.Member
	autonomous   *tests.Member
	supervised   *tests.Member
	collaborator *tests.Member
	caseA        models.LegalCase
	firmB        *tests.Firm
	adminB       *tests.Member
	deadlineB    models.Deadline
}

func newWorkflowWorld(t *testing.T) workflowWorld {
	t.Helper()
	firmA := tests.NewFirm(t, withVaultDisks())
	firmB := firmA.Another()
	caseB := firmB.Case(func(c *models.LegalCase) { c.Title = "Processo B" })
	adminB := firmB.Admin()
	deadlineB := firmB.Deadline(caseB.ID, func(d *models.Deadline) { d.AssigneeID = &adminB.User.ID })

	return workflowWorld{
		firmA: firmA, admin: firmA.Admin(), autonomous: firmA.Lawyer(),
		supervised: firmA.Supervised(), collaborator: firmA.Staff(),
		caseA: firmA.Case(func(c *models.LegalCase) { c.Title = "Ação de Cobrança A" }),
		firmB: firmB, adminB: adminB, deadlineB: deadlineB,
	}
}

func wfURL(deadlineID int64, action string) string {
	return fmt.Sprintf("/erp/juridico/prazos/%d/%s", deadlineID, action)
}

func wfPDF() webtest.File {
	body := fmt.Sprintf("%%PDF-1.4\n%% %s\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%%%EOF\n", wfPDFMarker)
	return webtest.File{Field: "proof", Name: "recibo do processo sigiloso.pdf", Content: []byte(body)}
}

func wfFilingForm(filedAt string) url.Values {
	return url.Values{"protocol_number": {wfProtocol}, "filed_at": {filedAt}}
}

func wfDeadlineIn(t *testing.T, firm *tests.Firm, caseID int64, status models.WorkflowStatus, assignee *int64) models.Deadline {
	t.Helper()
	return firm.Deadline(caseID, func(d *models.Deadline) {
		d.AssigneeID = assignee
		d.WorkflowStatus = &status
	})
}

func wfStatusOf(t *testing.T, firm *tests.Firm, deadlineID int64) models.WorkflowStatus {
	t.Helper()
	d, err := model.Find[models.Deadline](firm.Client.Context(), deadlineID)
	if err != nil {
		t.Fatal(err)
	}

	return d.Workflow()
}

func wfFileAs(t *testing.T, member *tests.Member, deadlineID int64) {
	t.Helper()
	member.Client().WithoutRedirects().From(fmt.Sprintf("/erp/juridico/prazos/%d", deadlineID)).
		Upload(wfURL(deadlineID, "protocolo"), wfFilingForm(wfPast), wfPDF()).
		AssertRedirect(fmt.Sprintf("/erp/juridico/prazos/%d", deadlineID))
}

func wfForm(kv ...string) url.Values {
	v := url.Values{}
	for i := 0; i+1 < len(kv); i += 2 {
		v.Set(kv[i], kv[i+1])
	}

	return v
}

func wfLatestProof(t *testing.T, firm *tests.Firm, deadlineID int64) models.FilingProof {
	t.Helper()
	p, err := vault.LatestProofFor(firm.Client.Context(), firm.Model.ID, deadlineID)
	if err != nil || p == nil {
		t.Fatalf("latest proof = %v, %v", p, err)
	}

	return *p
}

func wfAssertLogged(t *testing.T, firm *tests.Firm, deadlineID int64, action string, want map[string]any) {
	t.Helper()
	logs, err := model.Query[models.ActivityLog]().WhereEq("subject_id", deadlineID).WhereEq("action", action).Get(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	for _, log := range logs {
		if wfMapContains(log.Metadata.V, want) {
			return
		}
	}
	t.Fatalf("no %q row with %v", action, want)
}

func wfMapContains(got, want map[string]any) bool {
	for k, v := range want {
		if fmt.Sprint(got[k]) != fmt.Sprint(v) {
			return false
		}
	}

	return true
}

func wfAssertNoLogLeak(t *testing.T, firm *tests.Firm, deadlineID int64, forbidden ...string) {
	t.Helper()
	logs, err := model.Query[models.ActivityLog]().WhereEq("subject_id", deadlineID).Get(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	for _, log := range logs {
		raw := fmt.Sprint(log.Metadata.V)
		for _, word := range forbidden {
			if strings.Contains(raw, word) {
				t.Fatalf("log metadata leaked %q: %s", word, raw)
			}
		}
	}
}
