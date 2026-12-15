package feature_test

import (
	"bytes"
	"fmt"
	"strings"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestASealedCasesProofIsEncryptedAndHiddenFromNonMembers(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	sealed := w.firmA.Case(func(c *models.LegalCase) {
		c.Title = wfSealedTitleText
		c.ResponsibleUserID = &w.autonomous.User.ID
	})
	if err := legalcase.Seal(w.firmA.Client.Context(), &sealed, w.admin.User.ID); err != nil {
		t.Fatal(err)
	}
	d := wfDeadlineIn(t, w.firmA, sealed.ID, models.WorkflowInProgress, &w.autonomous.User.ID)
	wfFileAs(t, w.autonomous, d.ID)
	proof := wfLatestProof(t, w.firmA, d.ID)

	assertSealedProofStored(t, w, d.ID, proof)
	assertSealedHiddenFromNonMember(t, w, d.ID, proof.ID, sealed.ID)
	assertSealedVisibleToMember(t, w, d.ID)
}

func assertSealedProofStored(t *testing.T, w workflowWorld, deadlineID int64, proof models.FilingProof) {
	t.Helper()
	stored, err := storage.Use(vault.DiskName).GetWithLimit(w.firmA.Client.Context(), proof.StoragePath, 1024*1024)
	if err != nil || !proof.IsEncrypted || !strings.HasSuffix(proof.StoragePath, ".enc") || strings.Contains(string(stored), wfPDFMarker) {
		t.Fatalf("expected encrypted sealed proof, err=%v", err)
	}
	proto, err := vault.ProofProtocolNumber(w.firmA.Client.Context(), &proof)
	if err != nil || proof.ProtocolNumber == wfProtocol || proto != wfProtocol {
		t.Fatalf("protocol mismatch: raw=%q dec=%q err=%v", proof.ProtocolNumber, proto, err)
	}
	dl := w.admin.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d/comprovantes/%d", deadlineID, proof.ID)).AssertOK()
	if !strings.Contains(dl.Body, wfPDFMarker) || strings.Contains(proof.DownloadName(), "Joaquim") {
		t.Fatalf("unexpected sealed download body/name")
	}
}

func assertSealedHiddenFromNonMember(t *testing.T, w workflowWorld, deadlineID, proofID, sealedCaseID int64) {
	t.Helper()
	w.supervised.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d/comprovantes/%d", deadlineID, proofID)).AssertNotFound()
	w.supervised.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d", deadlineID)).AssertNotFound()
	for _, action := range []string{"atribuicao", "inicio", "protocolo", "conclusao", "devolucao"} {
		w.supervised.Client().Post(wfURL(deadlineID, action), wfForm("proof_matches", "1", "reason", "Motivo qualquer")).AssertNotFound()
	}
	open := wfDeadlineIn(t, w.firmA, sealedCaseID, models.WorkflowInProgress, &w.autonomous.User.ID)
	w.admin.Client().From(fmt.Sprintf("/erp/juridico/prazos/%d", open.ID)).
		Post(wfURL(open.ID, "atribuicao"), wfForm("assignee_id", fmt.Sprint(w.supervised.User.ID))).AssertInvalid("assignee_id")
}

func assertSealedVisibleToMember(t *testing.T, w workflowWorld, deadlineID int64) {
	t.Helper()
	show := w.autonomous.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d", deadlineID)).AssertOK()
	if show.Prop[string]("deadline.case_title") != wfSealedTitleText || show.Prop[string]("proofs.0.protocol_number") != wfProtocol {
		t.Fatalf("member did not see decrypted sealed detail")
	}
	wfAssertNoLogLeak(t, w.firmA, deadlineID, "Joaquim", wfProtocol)
}

func TestAnotherFirmsDeadlineIsNotFoundOnEveryRoute(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	id := w.deadlineB.ID
	w.admin.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d", id)).AssertNotFound()
	for _, action := range []string{"atribuicao", "inicio", "conclusao", "devolucao"} {
		w.admin.Client().Post(wfURL(id, action), wfForm("assignee_id", fmt.Sprint(w.admin.User.ID), "proof_matches", "1", "reason", "Motivo qualquer")).AssertNotFound()
	}
	w.admin.Client().Upload(wfURL(id, "protocolo"), wfFilingForm(wfPast), wfPDF()).AssertNotFound()
	assertFirmBDeadlineUnchanged(t, w, id)
}

func assertFirmBDeadlineUnchanged(t *testing.T, w workflowWorld, id int64) {
	t.Helper()
	if got := wfStatusOf(t, w.firmB, id); got != models.WorkflowAssigned {
		t.Fatalf("status changed to %s", got)
	}
	count, err := db.Table("filing_proofs").Count(w.firmA.Client.Context())
	if err != nil || count != 0 {
		t.Fatalf("expected 0 filing_proofs, got %d, %v", count, err)
	}
	if len(w.admin.Client().Get("/erp/juridico/prazos").AssertOK().Prop[[]any]("deadlines")) != 0 {
		t.Fatalf("expected 0 deadlines for firmA")
	}
}

func TestEachActionNeedsItsPermission(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	assigned := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowAssigned, &w.collaborator.User.ID)
	filed := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowInProgress, &w.admin.User.ID)
	wfFileAs(t, w.admin, filed.ID)

	assertCollaboratorCannotWork(t, w, assigned.ID, filed.ID)
	assertSupervisedCannotDoubleCheck(t, w, filed.ID)
}

func assertCollaboratorCannotWork(t *testing.T, w workflowWorld, assignedID, filedID int64) {
	t.Helper()
	showCollab := w.collaborator.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d", assignedID)).AssertOK()
	if showCollab.Prop[bool]("abilities.assign") || showCollab.Prop[bool]("abilities.start") {
		t.Fatalf("collaborator should not have assign/start abilities")
	}
	w.collaborator.Client().Post(wfURL(assignedID, "atribuicao"), wfForm("assignee_id", fmt.Sprint(w.admin.User.ID))).AssertForbidden()
	w.collaborator.Client().Post(wfURL(assignedID, "inicio"), nil).AssertForbidden()
	w.collaborator.Client().Upload(wfURL(filedID, "protocolo"), wfFilingForm(wfPast), wfPDF()).AssertForbidden()
}

func assertSupervisedCannotDoubleCheck(t *testing.T, w workflowWorld, filedID int64) {
	t.Helper()
	w.supervised.Client().Post(wfURL(filedID, "conclusao"), wfForm("proof_matches", "1")).AssertForbidden()
	w.supervised.Client().Post(wfURL(filedID, "devolucao"), wfForm("reason", "Motivo qualquer")).AssertForbidden()
	if got := wfStatusOf(t, w.firmA, filedID); got != models.WorkflowFiled {
		t.Fatalf("status = %s, want filed", got)
	}
	showAuto := w.autonomous.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d", filedID)).AssertOK()
	if !showAuto.Prop[bool]("abilities.check") || showAuto.Prop[bool]("abilities.is_filer") {
		t.Fatalf("unexpected abilities for autonomous")
	}
}

func TestNewDeadlinesWithoutAnAssigneeLandInTriageAndTheListFiltersByStatus(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	kase := w.firmA.Case(func(c *models.LegalCase) { c.Title = "Consulta pré-processual" })
	pub := w.firmA.Publication(func(p *models.Publication) {
		reason, status := "manual", "matched"
		p.SourceID, p.AvailabilityDate = "900000029", date.Date{Year: 2026, Month: time.September, Day: 4}
		p.LegalCaseID, p.MatchReason, p.Status = &kase.ID, &reason, status
	})
	createTriageAndAssigned(t, w, pub.ID, kase.ID)
	assertWorkflowListFilters(t, w, kase.ID)
	assertStaticRoutesNotShadowed(t, w)
}

func createTriageAndAssigned(t *testing.T, w workflowWorld, pubID, caseID int64) {
	t.Helper()
	w.admin.Client().WithoutRedirects().Post(fmt.Sprintf("/erp/juridico/publicacoes/%d/prazos", pubID), wfForm(
		"title", "Manifestação", "kind", "procedural", "length", "15", "unit", "business_days", "soft_offset_days", "2",
	)).AssertFound()
	fromPub, err := model.Query[models.Deadline]().WhereEq("legal_case_id", caseID).First(w.firmA.Client.Context())
	if err != nil || fromPub.WorkflowStatus == nil || *fromPub.WorkflowStatus != models.WorkflowTriage {
		t.Fatalf("expected triage from publication, got %+v, %v", fromPub, err)
	}
	w.admin.Client().WithoutRedirects().Post("/erp/juridico/prazos", wfForm(
		"legal_case_id", fmt.Sprint(w.caseA.ID), "title", "Contestação", "kind", "procedural",
		"trigger_kind", "availability", "trigger_date", "2026-09-04", "length", "15",
		"unit", "business_days", "assignee_id", fmt.Sprint(w.autonomous.User.ID), "soft_offset_days", "2",
	)).AssertFound()
	assigned, err := model.Query[models.Deadline]().WhereEq("legal_case_id", w.caseA.ID).First(w.firmA.Client.Context())
	if err != nil || assigned.WorkflowStatus == nil || *assigned.WorkflowStatus != models.WorkflowAssigned {
		t.Fatalf("expected assigned deadline, got %+v, %v", assigned, err)
	}
	w.firmA.Deadline(w.caseA.ID, func(d *models.Deadline) { d.AssigneeID = &w.admin.User.ID })
}

func assertWorkflowListFilters(t *testing.T, w workflowWorld, triageCaseID int64) {
	t.Helper()
	fromPub, err := model.Query[models.Deadline]().WhereEq("legal_case_id", triageCaseID).First(w.firmA.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	triage := w.admin.Client().Get("/erp/juridico/prazos?workflow_status=triage").AssertOK()
	if len(triage.Prop[[]any]("deadlines")) != 1 || triage.Prop[int64]("deadlines.0.id") != fromPub.ID || triage.Prop[string]("deadlines.0.workflow_status") != "triage" {
		t.Fatalf("unexpected triage filter result")
	}
	if got := len(w.admin.Client().Get("/erp/juridico/prazos?workflow_status=assigned").AssertOK().Prop[[]any]("deadlines")); got != 2 {
		t.Fatalf("assigned count = %d, want 2", got)
	}
	if got := len(w.admin.Client().Get("/erp/juridico/prazos?workflow_status=filed").AssertOK().Prop[[]any]("deadlines")); got != 0 {
		t.Fatalf("filed count = %d, want 0", got)
	}
}

func assertStaticRoutesNotShadowed(t *testing.T, w workflowWorld) {
	t.Helper()
	tests.AssertInertia(t, w.admin.Client().Get("/erp/juridico/prazos/novo").AssertOK(), "Erp/Law/Deadlines/Create", nil)
	preview := tests.JSON(w.admin.Client()).Get(fmt.Sprintf(
		"/erp/juridico/prazos/calculo?legal_case_id=%d&kind=procedural&trigger_kind=publication&trigger_date=2026-03-06&length=5&unit=business_days",
		w.caseA.ID,
	)).AssertOK()
	if !strings.Contains(preview.Body, `"ready":true`) {
		t.Fatalf("expected ready preview, got %s", preview.Body)
	}
}

func TestTheFilerCannotReturnTheirOwnFiling(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	d := wfDeadlineIn(t, w.firmA, w.caseA.ID, models.WorkflowInProgress, &w.autonomous.User.ID)
	wfFileAs(t, w.autonomous, d.ID)

	w.autonomous.Client().From(fmt.Sprintf("/erp/juridico/prazos/%d", d.ID)).
		Post(wfURL(d.ID, "devolucao"), wfForm("reason", "Quero corrigir o anexo")).
		AssertInvalidMessage("workflow", "quem protocolou não pode conferir")
	if got := wfStatusOf(t, w.firmA, d.ID); got != models.WorkflowFiled {
		t.Fatalf("status = %s, want filed", got)
	}
}

func TestSealingACaseReencryptsProofMetadataWithoutChangingVaultCiphertext(t *testing.T) {
	t.Parallel()
	w := newWorkflowWorld(t)
	kase := w.firmA.Case(func(c *models.LegalCase) { c.Title = wfSealedTitleText; c.ResponsibleUserID = &w.autonomous.User.ID })
	d := wfDeadlineIn(t, w.firmA, kase.ID, models.WorkflowInProgress, &w.autonomous.User.ID)
	wfFileAs(t, w.autonomous, d.ID)
	w.admin.Client().WithoutRedirects().Post(wfURL(d.ID, "devolucao"), wfForm("reason", "Recibo ilegível")).AssertFound()
	plain := wfLatestProof(t, w.firmA, d.ID)
	storedBefore := readPlainProofBytes(t, w, plain)
	if err := legalcase.Seal(w.firmA.Client.Context(), &kase, w.admin.User.ID); err != nil {
		t.Fatal(err)
	}
	assertSealedResealState(t, w, d.ID, plain, storedBefore)
	if err := legalcase.Unseal(w.firmA.Client.Context(), &kase); err != nil {
		t.Fatal(err)
	}
	assertUnsealedResealState(t, w, plain, storedBefore)
}

func readPlainProofBytes(t *testing.T, w workflowWorld, plain models.FilingProof) []byte {
	t.Helper()
	storedBefore, err := storage.Use(vault.DiskName).GetWithLimit(w.firmA.Client.Context(), plain.StoragePath, 1024*1024)
	if err != nil || plain.IsEncrypted {
		t.Fatalf("plain proof error: %+v, %v", plain, err)
	}

	return storedBefore
}

func assertSealedResealState(t *testing.T, w workflowWorld, deadlineID int64, plain models.FilingProof, storedBefore []byte) {
	t.Helper()
	sealed, err := model.Find[models.FilingProof](w.firmA.Client.Context(), plain.ID)
	if err != nil || !sealed.IsEncrypted || sealed.StoragePath != plain.StoragePath || sealed.Sha256 != plain.Sha256 {
		t.Fatalf("unexpected sealed proof: %+v, %v", sealed, err)
	}
	stored, err := storage.Use(vault.DiskName).GetWithLimit(w.firmA.Client.Context(), sealed.StoragePath, 1024*1024)
	if err != nil || !bytes.Equal(stored, storedBefore) || strings.Contains(string(stored), wfPDFMarker) {
		t.Fatalf("vault ciphertext changed or leaked marker")
	}
	assertSealedMetadataAndDownload(t, w, deadlineID, &sealed)
}

func assertSealedMetadataAndDownload(t *testing.T, w workflowWorld, deadlineID int64, sealed *models.FilingProof) {
	t.Helper()
	proto, _ := vault.ProofProtocolNumber(w.firmA.Client.Context(), sealed)
	reason, _ := vault.ProofReturnReason(w.firmA.Client.Context(), sealed)
	if sealed.ProtocolNumber == wfProtocol || proto != wfProtocol || reason == nil || *reason != "Recibo ilegível" {
		t.Fatalf("sealed metadata mismatch: proto=%q reason=%v", proto, reason)
	}
	dl := w.autonomous.Client().Get(fmt.Sprintf("/erp/juridico/prazos/%d/comprovantes/%d", deadlineID, sealed.ID)).AssertOK()
	if !strings.Contains(dl.Body, wfPDFMarker) {
		t.Fatalf("expected plaintext PDF on download")
	}
}

func assertUnsealedResealState(t *testing.T, w workflowWorld, plain models.FilingProof, storedBefore []byte) {
	t.Helper()
	restored, err := model.Find[models.FilingProof](w.firmA.Client.Context(), plain.ID)
	if err != nil || restored.IsEncrypted || restored.StoragePath != plain.StoragePath || restored.ProtocolNumber != wfProtocol {
		t.Fatalf("unexpected unsealed proof: %+v, %v", restored, err)
	}
	stored, err := storage.Use(vault.DiskName).GetWithLimit(w.firmA.Client.Context(), restored.StoragePath, 1024*1024)
	if err != nil || !bytes.Equal(stored, storedBefore) {
		t.Fatalf("vault ciphertext changed on unseal")
	}
	contents, err := vault.ProofContents(w.firmA.Client.Context(), &restored)
	if err != nil || !bytes.HasPrefix(contents, []byte("%PDF")) {
		t.Fatalf("expected PDF contents after unseal, err=%v", err)
	}
}
