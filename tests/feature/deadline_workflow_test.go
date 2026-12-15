package feature_test

import (
	"bytes"
	"fmt"
	"net/url"
	"strings"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/storage"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestADeadlineGoesFromTriageToCompletedWithASecondUserChecking(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	d := w.firmA.Deadline(w.caseA.ID)
	if d.Workflow() != models.WorkflowTriage {
		t.Fatalf("expected triage, got %s", d.Workflow())
	}
	w.admin.Client().WithoutRedirects().Post(wfURL(d.ID, "atribuicao"), wfForm("assignee_id", fmt.Sprint(w.autonomous.User.ID))).AssertFound()
	w.autonomous.Client().WithoutRedirects().Post(wfURL(d.ID, "inicio"), nil).AssertFound()
	wfFileAs(t, w.admin, d.ID)
	assertFiledBeforeDoubleCheck(t, w, d.ID)
	completeBySecondUser(t, w, d.ID)
}

func assertFiledBeforeDoubleCheck(t *testing.T, w workflowWorld, deadlineID int64) {
	t.Helper()
	if got := wfStatusOf(t, w.firmA, deadlineID); got != models.WorkflowFiled {
		t.Fatalf("status = %s, want filed", got)
	}
	w.admin.Client().From(fmt.Sprintf("/erp/juridico/prazos/%d", deadlineID)).
		Post(wfURL(deadlineID, "conclusao"), wfForm("proof_matches", "1")).AssertInvalid("workflow")
	show := w.admin.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d", deadlineID)).AssertOK()
	if show.Prop[string]("deadline.workflow_status") != "filed" || show.Prop[bool]("abilities.check") || !show.Prop[bool]("abilities.is_filer") {
		t.Fatalf("unexpected show abilities/status")
	}
	if len(show.Prop[[]any]("proofs")) != 1 || show.Prop[string]("proofs.0.protocol_number") != wfProtocol {
		t.Fatalf("unexpected proofs prop")
	}
}

func completeBySecondUser(t *testing.T, w workflowWorld, deadlineID int64) {
	t.Helper()
	w.autonomous.Client().From(fmt.Sprintf("/erp/juridico/prazos/%d", deadlineID)).
		Post(wfURL(deadlineID, "conclusao"), nil).AssertInvalid("proof_matches")
	w.autonomous.Client().WithoutRedirects().
		Post(wfURL(deadlineID, "conclusao"), wfForm("proof_matches", "1")).
		AssertRedirect(fmt.Sprintf("/erp/juridico/prazos/%d", deadlineID))
	done, err := model.Find[models.Deadline](w.firmA.Client.Context(), deadlineID)
	if err != nil || done.Workflow() != models.WorkflowCompleted || done.CompletedAt == nil {
		t.Fatalf("expected completed deadline, got %+v, %v", done, err)
	}
	proof := wfLatestProof(t, w.firmA, deadlineID)
	if proof.ReviewStatus == nil || *proof.ReviewStatus != "approved" || *proof.ReviewedByID != w.autonomous.User.ID {
		t.Fatalf("unexpected proof review: %+v", proof)
	}
	assertFullWorkflowLogs(t, w, deadlineID)
}

func assertFullWorkflowLogs(t *testing.T, w workflowWorld, deadlineID int64) {
	t.Helper()
	steps := [][3]string{
		{"deadline.assigned", "triage", "assigned"},
		{"deadline.started", "assigned", "in_progress"},
		{"deadline.filed", "in_progress", "filed"},
		{"deadline.double_checked", "filed", "completed"},
	}
	for _, s := range steps {
		wfAssertLogged(t, w.firmA, deadlineID, s[0], map[string]any{"from": s[1], "to": s[2]})
	}
	wfAssertLogged(t, w.firmA, deadlineID, "deadline.completed", map[string]any{"legal_case_id": w.caseA.ID})
	list := w.admin.Client().Get("/erp/juridico/prazos").AssertOK()
	if len(list.Prop[[]any]("deadlines")) != 0 {
		t.Fatalf("expected 0 open deadlines after completion")
	}
}

func TestTheCheckerReturnsAFilingWithAReasonKeptOutOfTheLog(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	d := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowInProgress, &w.supervised.User.ID)
	wfFileAs(t, w.supervised, d.ID)
	w.autonomous.Client().From(fmt.Sprintf("/erp/juridico/prazos/%d", d.ID)).Post(wfURL(d.ID, "devolucao"), nil).AssertInvalid("reason")
	reason := "Documento errado: recibo de outro processo"
	w.autonomous.Client().WithoutRedirects().Post(wfURL(d.ID, "devolucao"), wfForm("reason", reason)).AssertFound()
	assertReturnedState(t, w, d.ID, reason)
	wfFileAs(t, w.supervised, d.ID)
	proofs, err := vault.AllProofsFor(w.firmA.Client.Context(), w.firmA.Model.ID, d.ID)
	if err != nil || len(proofs) != 2 {
		t.Fatalf("proofs = %d, %v", len(proofs), err)
	}
	w.autonomous.Client().WithoutRedirects().Post(wfURL(d.ID, "conclusao"), wfForm("proof_matches", "1")).AssertFound()
	if got := wfStatusOf(t, w.firmA, d.ID); got != models.WorkflowCompleted {
		t.Fatalf("status = %s, want completed", got)
	}
}

func assertReturnedState(t *testing.T, w workflowWorld, deadlineID int64, reason string) {
	t.Helper()
	returned, err := model.Find[models.Deadline](w.firmA.Client.Context(), deadlineID)
	if err != nil || returned.Workflow() != models.WorkflowInProgress || returned.CompletedAt != nil {
		t.Fatalf("unexpected returned deadline: %+v, %v", returned, err)
	}
	proof := wfLatestProof(t, w.firmA, deadlineID)
	gotReason, err := vault.ProofReturnReason(w.firmA.Client.Context(), &proof)
	if err != nil || proof.ReviewStatus == nil || *proof.ReviewStatus != "returned" || gotReason == nil || *gotReason != reason {
		t.Fatalf("unexpected proof return state: %+v, %v, %v", proof, gotReason, err)
	}
	wfAssertLogged(t, w.firmA, deadlineID, "deadline.returned", map[string]any{"from": "filed", "to": "in_progress"})
	wfAssertNoLogLeak(t, w.firmA, deadlineID, "Documento errado", wfProtocol)
}

func TestForbiddenTransitionsArePtBrValidationErrors(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	uid := &w.admin.User.ID
	triage := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowTriage, nil)
	assigned := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowAssigned, uid)
	inProgress := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowInProgress, uid)
	filed := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowFiled, uid)
	completed := w.firmA.Deadline(w.caseA.ID, func(d *models.Deadline) {
		st, now := models.WorkflowCompleted, time.Now().UTC()
		d.AssigneeID, d.WorkflowStatus, d.CompletedAt = uid, &st, &now
	})

	assertInvalidMatrix(t, w, triage, assigned, inProgress, filed, completed)
	assertInvalidFilings(t, w, triage, assigned, filed, completed)
	w.autonomous.Client().From(fmt.Sprintf("/erp/juridico/prazos/%d", filed.ID)).
		Post(wfURL(filed.ID, "conclusao"), wfForm("proof_matches", "1")).
		AssertInvalidMessage("workflow", "não tem comprovante")
}

func assertInvalidMatrix(t *testing.T, w workflowWorld, list ...models.Deadline) {
	t.Helper()
	assign, check, ret := wfForm("assignee_id", fmt.Sprint(w.autonomous.User.ID)), wfForm("proof_matches", "1"), wfForm("reason", "Motivo qualquer")
	runInvalidCases(t, w, list[0], map[string]url.Values{"inicio": nil, "conclusao": check, "devolucao": ret})
	runInvalidCases(t, w, list[1], map[string]url.Values{"conclusao": check, "devolucao": ret})
	runInvalidCases(t, w, list[2], map[string]url.Values{"inicio": nil, "conclusao": check, "devolucao": ret})
	runInvalidCases(t, w, list[3], map[string]url.Values{"atribuicao": assign, "inicio": nil})
	runInvalidCases(t, w, list[4], map[string]url.Values{"atribuicao": assign, "inicio": nil, "conclusao": check, "devolucao": ret})
}

func runInvalidCases(t *testing.T, w workflowWorld, d models.Deadline, actions map[string]url.Values) {
	t.Helper()
	before := d.Workflow()
	for act, body := range actions {
		w.admin.Client().From(fmt.Sprintf("/erp/juridico/prazos/%d", d.ID)).Post(wfURL(d.ID, act), body).AssertInvalid("workflow")
		if got := wfStatusOf(t, w.firmA, d.ID); got != before {
			t.Fatalf("%s on %s changed status to %s", act, before, got)
		}
	}
}

func assertInvalidFilings(t *testing.T, w workflowWorld, list ...models.Deadline) {
	t.Helper()
	for _, d := range list {
		w.admin.Client().From(fmt.Sprintf("/erp/juridico/prazos/%d", d.ID)).
			Upload(wfURL(d.ID, "protocolo"), wfFilingForm(wfPast), wfPDF()).AssertInvalid("workflow")
	}
	count, err := db.Table("filing_proofs").Where("firm_id", "=", w.firmA.Model.ID).Count(w.firmA.Client.Context())
	if err != nil || count != 0 {
		t.Fatalf("expected 0 filing_proofs, got %d, %v", count, err)
	}
}

func TestOnlyTheAssigneeStartsAndOnlyEligibleLawyersAreAssigned(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	d := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowAssigned, &w.autonomous.User.ID)
	back := fmt.Sprintf("/erp/juridico/prazos/%d", d.ID)

	w.admin.Client().From(back).Post(wfURL(d.ID, "inicio"), nil).AssertInvalidMessage("workflow", "Somente o responsável")
	for _, badID := range []int64{w.collaborator.User.ID, w.adminB.User.ID} {
		w.admin.Client().From(back).Post(wfURL(d.ID, "atribuicao"), wfForm("assignee_id", fmt.Sprint(badID))).AssertInvalid("assignee_id")
	}
	w.admin.Client().WithoutRedirects().Post(wfURL(d.ID, "atribuicao"), wfForm("assignee_id", fmt.Sprint(w.supervised.User.ID))).AssertFound()
	reassigned, err := model.Find[models.Deadline](w.firmA.Client.Context(), d.ID)
	if err != nil || *reassigned.AssigneeID != w.supervised.User.ID || reassigned.Workflow() != models.WorkflowAssigned {
		t.Fatalf("unexpected reassigned deadline: %+v, %v", reassigned, err)
	}
	wfAssertLogged(t, w.firmA, d.ID, "deadline.assigned", map[string]any{
		"from": "assigned", "to": "assigned", "assignee_id": w.supervised.User.ID, "previous_assignee_id": w.autonomous.User.ID,
	})
}

func TestFilingRequiresARealSmallProofAndAPastDate(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	d := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowInProgress, &w.admin.User.ID)
	back := fmt.Sprintf("/erp/juridico/prazos/%d", d.ID)

	assertInvalidProofFiles(t, w, d.ID, back)
	assertInvalidFilingFields(t, w, d.ID, back)
	if wfStatusOf(t, w.firmA, d.ID) != models.WorkflowInProgress {
		t.Fatalf("expected status to remain in_progress")
	}
	png := webtest.File{Field: "proof", Name: "print.png", Content: []byte("\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR")}
	w.admin.Client().WithoutRedirects().Upload(wfURL(d.ID, "protocolo"), wfFilingForm(wfPast), png).AssertFound()
	if got := wfLatestProof(t, w.firmA, d.ID); got.Mime != "image/png" {
		t.Fatalf("mime = %q, want image/png", got.Mime)
	}
}

func assertInvalidProofFiles(t *testing.T, w workflowWorld, deadlineID int64, back string) {
	t.Helper()
	u := wfURL(deadlineID, "protocolo")
	w.admin.Client().From(back).Upload(u, wfFilingForm(wfPast)).AssertInvalidMessage("proof", "Anexe o comprovante")
	fakePDF := webtest.File{Field: "proof", Name: "recibo.pdf", Content: []byte("hello, not a pdf")}
	w.admin.Client().From(back).Upload(u, wfFilingForm(wfPast), fakePDF).AssertInvalidMessage("proof", "PDF, JPG ou PNG")
	big := append([]byte("%PDF-1.4\n"), bytes.Repeat([]byte{'0'}, 5*1024*1024+10)...)
	w.admin.Client().From(back).Upload(u, wfFilingForm(wfPast), webtest.File{Field: "proof", Name: "recibo.pdf", Content: big}).
		AssertInvalidMessage("proof", "no máximo 5 MB")
}

func assertInvalidFilingFields(t *testing.T, w workflowWorld, deadlineID int64, back string) {
	t.Helper()
	u := wfURL(deadlineID, "protocolo")
	w.admin.Client().From(back).Upload(u, wfFilingForm(wfFuture), wfPDF()).AssertInvalidMessage("filed_at", "não podem estar no futuro")
	w.admin.Client().From(back).Upload(u, url.Values{"protocol_number": {""}, "filed_at": {"ontem"}}, wfPDF()).AssertInvalid("protocol_number")
	w.admin.Client().From(back).Upload(u, url.Values{"protocol_number": {wfProtocol}, "filed_at": {"ontem"}}, wfPDF()).
		AssertInvalidMessage("filed_at", "data e hora válidas")
}

func TestAFilingAfterTheFatalDateIsAcceptedWithAWarning(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	d := w.firmA.Deadline(w.caseA.ID, func(d *models.Deadline) {
		st := models.WorkflowInProgress
		d.AssigneeID, d.WorkflowStatus = &w.admin.User.ID, &st
		d.SoftDeadline = date.Date{Year: 2026, Month: time.January, Day: 5}
		d.FatalDeadline = date.Date{Year: 2026, Month: time.January, Day: 9}
	})
	want := "Protocolo registrado após o prazo fatal, no horário local do juízo (America/Sao_Paulo; Art. 213, parágrafo único, CPC). Verifique a tempestividade antes da conferência."
	w.admin.Client().WithoutRedirects().Upload(wfURL(d.ID, "protocolo"), wfFilingForm(wfPast), wfPDF()).
		AssertFound().AssertSessionHas("warning", want)
	if got := wfStatusOf(t, w.firmA, d.ID); got != models.WorkflowFiled {
		t.Fatalf("status = %s, want filed", got)
	}
	wfAssertLogged(t, w.firmA, d.ID, "deadline.filed", map[string]any{"after_fatal_deadline": true})
}

func TestProofsDownloadPrivatelyAndOnlyThroughTheirDeadline(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	d := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowInProgress, &w.admin.User.ID)
	wfFileAs(t, w.admin, d.ID)
	proof := wfLatestProof(t, w.firmA, d.ID)

	assertEncryptedProofStorage(t, w.firmA, proof)
	assertProofDownloadAnd404s(t, w, d.ID, proof)
}

func assertProofDownloadAnd404s(t *testing.T, w workflowWorld, deadlineID int64, proof models.FilingProof) {
	t.Helper()
	download := fmt.Sprintf("/erp/juridico/prazos/%d/comprovantes/%d", deadlineID, proof.ID)
	res := w.collaborator.Client().Get(download).AssertOK().
		AssertHeader("X-Content-Type-Options", "nosniff").AssertHeader("Content-Type", "application/pdf")
	if !strings.Contains(res.Header.Get("Content-Disposition"), "attachment") || !strings.Contains(res.Header.Get("Content-Disposition"), proof.DownloadName()) || !strings.Contains(res.Body, wfPDFMarker) {
		t.Fatalf("unexpected download response: disp=%q", res.Header.Get("Content-Disposition"))
	}
	w.adminB.Client().Get(download).AssertNotFound()
	other := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowInProgress, &w.admin.User.ID)
	w.admin.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d/comprovantes/%d", other.ID, proof.ID)).AssertNotFound()
	w.adminB.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d/comprovantes/%d", w.deadlineB.ID, proof.ID)).AssertNotFound()
}

func assertEncryptedProofStorage(t *testing.T, firm *tests.Firm, proof models.FilingProof) {
	t.Helper()
	prefix := fmt.Sprintf("firms/%d/documents/", firm.Model.ID)
	if !strings.HasPrefix(proof.StoragePath, prefix) || !strings.HasSuffix(proof.StoragePath, ".enc") || strings.Contains(proof.StoragePath, "recibo") || proof.IsEncrypted || len(proof.Sha256) != 64 {
		t.Fatalf("unexpected proof storage metadata: %+v", proof)
	}
	stored, err := storage.Use(vault.DiskName).GetWithLimit(firm.Client.Context(), proof.StoragePath, 1024*1024)
	if err != nil || strings.Contains(string(stored), wfPDFMarker) {
		t.Fatalf("expected encrypted bytes without marker, err=%v", err)
	}
}
