package feature_test

import (
	"context"
	"errors"
	"fmt"
	"net/http"
	"slices"
	"strings"
	"testing"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/docvalidation"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestDeterministicAgeKindAndIndeterminadoEvaluation(t *testing.T) {
	t.Parallel()

	today := date.Of(tests.At(t, "2026-12-06"))
	okOut := baseModelOutput("comprovante_residencia", "2026-10-01")
	assertEvalOkAndOld(t, okOut, today)
	assertEvalMismatchAndIndet(t, okOut, today)
	assertEvalFutureAndBounded(t, okOut, today)
}

func baseModelOutput(kind, issueDate string) docvalidation.ModelValidationOutput {
	return docvalidation.ModelValidationOutput{
		DetectedKind: kind, Legibility: "ok", DetectedIssueDate: &issueDate,
		HolderNameMatches: "match", Completeness: "complete", Confidence: "high", Summary: "OK",
	}
}

func assertEvalOkAndOld(t *testing.T, okOut docvalidation.ModelValidationOutput, d date.Date) {
	t.Helper()

	eval := docvalidation.EvaluateFindings("comprovante_residencia", int32Ptr(90), okOut, d)
	if eval.Outcome != "ok" || eval.KindMatches == nil || !*eval.KindMatches || eval.AgeDays == nil || *eval.AgeDays != 66 || eval.WithinMaxAge == nil || !*eval.WithinMaxAge {
		t.Fatalf("unexpected ok eval: %+v", eval)
	}
	oldOut := baseModelOutput("comprovante_residencia", "2026-08-01")
	evalOld := docvalidation.EvaluateFindings("comprovante_residencia", int32Ptr(90), oldOut, d)
	if evalOld.Outcome != "requer_atencao" || evalOld.AgeDays == nil || *evalOld.AgeDays != 127 || evalOld.WithinMaxAge == nil || *evalOld.WithinMaxAge {
		t.Fatalf("unexpected old eval: %+v", evalOld)
	}
}

func assertEvalMismatchAndIndet(t *testing.T, okOut docvalidation.ModelValidationOutput, d date.Date) {
	t.Helper()

	mismatch := okOut
	mismatch.DetectedKind = "cpf"
	evalMis := docvalidation.EvaluateFindings("comprovante_residencia", int32Ptr(90), mismatch, d)
	if evalMis.Outcome != "requer_atencao" || evalMis.KindMatches == nil || *evalMis.KindMatches {
		t.Fatalf("unexpected mismatch eval: %+v", evalMis)
	}
	indet := docvalidation.ModelValidationOutput{
		DetectedKind: "indeterminado", Legibility: "indeterminado",
		HolderNameMatches: "indeterminado", Completeness: "indeterminado", Confidence: "indeterminado",
	}
	evalInd := docvalidation.EvaluateFindings("rg_cnh", int32Ptr(90), indet, d)
	if evalInd.Outcome != "requer_atencao" || evalInd.KindMatches != nil || evalInd.WithinMaxAge != nil || len(evalInd.Issues) == 0 {
		t.Fatalf("unexpected indet eval: %+v", evalInd)
	}
}

func assertEvalFutureAndBounded(t *testing.T, okOut docvalidation.ModelValidationOutput, d date.Date) {
	t.Helper()

	future := baseModelOutput("rg_cnh", "2026-12-10")
	evalFut := docvalidation.EvaluateFindings("rg_cnh", nil, future, d)
	if evalFut.Outcome != "requer_atencao" || evalFut.WithinMaxAge == nil || *evalFut.WithinMaxAge || !slices.Contains(evalFut.Issues, "Data de emissão posterior à data atual.") {
		t.Fatalf("unexpected future eval: %+v", evalFut)
	}
	bounded := okOut
	bounded.Summary = strings.Repeat("s", 1500)
	for i := range 30 {
		bounded.Issues = append(bounded.Issues, fmt.Sprintf("Problema #%d: %s", i, strings.Repeat("x", 400)))
	}
	evalB := docvalidation.EvaluateFindings("comprovante_residencia", int32Ptr(90), bounded, d)
	if len(evalB.Issues) > 20 || len([]rune(evalB.Summary)) > 1000 {
		t.Fatalf("unbounded output: issues=%d summary=%d", len(evalB.Issues), len([]rune(evalB.Summary)))
	}
}

func TestPolicyAndCrossFirmIsolationAreEnforced(t *testing.T) {
	t.Parallel()

	f := newDocValFixture(t, true)
	tests.AssertForbidden(t, tests.JSON(f.staffA.Client()).PostJSON(reqPath(f.legalCase.ID, ""), map[string]any{
		"label": "RG", "expected_kind": "rg_cnh", "contact_id": f.contact.ID,
	}))
	f.adminA.Client().WithoutRedirects().PostJSON(reqPath(f.legalCase.ID, ""), map[string]any{
		"label": "Comprovante de residência", "expected_kind": "comprovante_residencia", "max_age_days": 90, "contact_id": f.contact.ID,
	}).AssertFound()
	req, err := model.Query[models.DocumentRequirement]().WhereEq("firm_id", f.firmA.Model.ID).WhereEq("legal_case_id", f.legalCase.ID).First(f.firmA.Client.Context())
	fatal(t, err)
	tests.AssertNotFound(t,
		tests.JSON(f.adminB.Client()).PostJSON(reqPath(f.legalCase.ID, fmt.Sprintf("/%d/decisao", req.ID)), map[string]any{"status": "validado"}),
		tests.JSON(f.adminB.Client()).PostJSON(reqPath(f.legalCase.ID, "/99999999/decisao"), map[string]any{"status": "validado"}),
	)
	tests.JSON(f.adminB.Client()).Delete(reqPath(f.legalCase.ID, fmt.Sprintf("/%d", req.ID))).AssertNotFound()
	assertWhitespaceLabelAndCaseViewGate(t, f, &req)
}

func assertWhitespaceLabelAndCaseViewGate(t *testing.T, f docValFixture, req *models.DocumentRequirement) {
	t.Helper()

	tests.AssertValidation422(t, tests.JSON(f.adminA.Client()).PostJSON(reqPath(f.legalCase.ID, ""), map[string]any{
		"label": "   ", "expected_kind": "rg_cnh", "contact_id": f.contact.ID,
	}), "label")
	docOnly := f.firmA.UserWith(policies.PermissionValidateDocuments)
	tests.JSON(docOnly.Client()).PostJSON(reqPath(f.legalCase.ID, ""), map[string]any{
		"label": "RG", "expected_kind": "rg_cnh", "contact_id": f.contact.ID,
	}).AssertNotFound()
	tests.JSON(docOnly.Client()).PostJSON(reqPath(f.legalCase.ID, fmt.Sprintf("/%d/decisao", req.ID)), map[string]any{"status": "validado"}).AssertNotFound()
	assertDocValServiceGuards(t, f, docOnly, req)
}

func assertDocValServiceGuards(t *testing.T, f docValFixture, docOnly *tests.Member, req *models.DocumentRequirement) {
	t.Helper()

	doc := createCaseDoc(t, f.firmA, f.adminA, f.legalCase.ID, f.contact.ID, "Doc Caso Restrito")
	noPerm := f.firmA.UserWith()
	_, valErr := docvalidation.Validate(f.firmA.Client.Context(), false, &docOnly.User, req, &doc)
	assertHTTPStatusErr(t, valErr, http.StatusNotFound)
	_, inspErr := docvalidation.InspectCaseRequirements(f.firmA.Client.Context(), &docOnly.User, f.firmA.Model.ID, f.legalCase.ID)
	assertHTTPStatusErr(t, inspErr, http.StatusNotFound)
	_, forbErr := docvalidation.InspectCaseRequirements(f.firmA.Client.Context(), &noPerm.User, f.firmA.Model.ID, f.legalCase.ID)
	assertHTTPStatusErr(t, forbErr, http.StatusForbidden)
}

func assertHTTPStatusErr(t *testing.T, err error, want int) {
	t.Helper()

	var wErr *web.Error
	if !errors.As(err, &wErr) || wErr.Status != want {
		t.Fatalf("got err=%v, want HTTP status %d", err, want)
	}
}

func TestAiGateOffUsesManualValidationWithZeroProviderCalls(t *testing.T) {
	t.Parallel()

	f := newDocValFixture(t, false)
	provider := newScriptedDocProvider()
	services.From(f.firmA.Client.Context()).DocumentValidator = provider
	req := createDocReq(t, f.firmA, f.legalCase.ID, f.contact.ID, f.adminA.User.ID, "Comprovante", "comprovante_residencia", int32Ptr(90))
	doc := createCaseDoc(t, f.firmA, f.adminA, f.legalCase.ID, f.contact.ID, "Comprovante")

	outcome := validateReq(t, f.firmA, f.adminA, &req, &doc)
	if outcome != docvalidation.OutcomeManual || len(provider.captured()) != 0 {
		t.Fatalf("outcome=%s calls=%d", outcome, len(provider.captured()))
	}
	refreshed := reloadReq(t, f.firmA, req.ID)
	if !refreshed.ManualValidation || refreshed.Status != "recebido" {
		t.Fatalf("refreshed = %+v", refreshed)
	}
}

func TestSealedCaseNeverSendsDocumentOrCaseDataToProvider(t *testing.T) {
	t.Parallel()

	f := newDocValFixture(t, true, withValidationGemini())
	provider := newScriptedDocProvider()
	services.From(f.firmA.Client.Context()).DocumentValidator = provider
	fatal(t, legalcase.Seal(f.firmA.Client.Context(), &f.legalCase, f.adminA.User.ID))
	req := createDocReq(t, f.firmA, f.legalCase.ID, f.contact.ID, f.adminA.User.ID, "RG sigiloso", "rg_cnh", nil)
	doc := createCaseDoc(t, f.firmA, f.adminA, f.legalCase.ID, f.contact.ID, "RG")

	outcome := validateReq(t, f.firmA, f.adminA, &req, &doc)
	if outcome != docvalidation.OutcomeSealed || len(provider.captured()) != 0 {
		t.Fatalf("outcome=%s calls=%d", outcome, len(provider.captured()))
	}
	toolOut, err := docvalidation.InspectCaseRequirements(f.firmA.Client.Context(), &f.adminA.User, f.firmA.Model.ID, f.legalCase.ID)
	if err != nil || toolOut.Outcome != "sealed_placeholder" || toolOut.Message != docvalidation.SealedPlaceholder {
		t.Fatalf("toolOut = %+v (%v)", toolOut, err)
	}
}

func TestValidationIsAppendOnlyMinimalPiiAndStaffConfirmed(t *testing.T) {
	t.Parallel()

	f := newDocValFixture(t, true, withValidationGemini())
	provider := newScriptedDocProvider()
	services.From(f.firmA.Client.Context()).DocumentValidator = provider
	req := createDocReq(t, f.firmA, f.legalCase.ID, f.contact.ID, f.adminA.User.ID, "Comprovante de residência", "comprovante_residencia", int32Ptr(90))
	doc := createCaseDoc(t, f.firmA, f.adminA, f.legalCase.ID, f.contact.ID, "Conta de Luz")

	if outcome := validateReq(t, f.firmA, f.adminA, &req, &doc); outcome != docvalidation.OutcomeQueued {
		t.Fatalf("outcome=%s, want queued", outcome)
	}
	assertMinimalPiiSent(t, provider.captured())
	assertAppendOnlyAndStaffConfirm(t, f, &req, &doc)
}

func assertMinimalPiiSent(t *testing.T, reqs []docvalidation.CompletionRequest) {
	t.Helper()

	if len(reqs) != 1 || len(reqs[0].Messages) < 2 {
		t.Fatalf("unexpected captured requests: %+v", reqs)
	}
	msg := reqs[0].Messages[1]
	if !strings.Contains(msg.Content, "Maria Clara Oliveira") || strings.Contains(msg.Content, "maria@cliente.com.br") ||
		strings.Contains(msg.Content, "11999990000") || strings.Contains(msg.Content, "1000222-33.2026.8.26.0100") {
		t.Fatalf("PII leakage or missing name in prompt: %s", msg.Content)
	}
	if len(msg.Parts) < 2 || msg.Parts[1].Kind != "document" {
		t.Fatalf("expected document ContentPart, got %+v", msg.Parts)
	}
}

func assertAppendOnlyAndStaffConfirm(t *testing.T, f docValFixture, req *models.DocumentRequirement, doc *models.VaultDocument) {
	t.Helper()

	refreshed := reloadReq(t, f.firmA, req.ID)
	if refreshed.Status != "recebido" {
		t.Fatalf("status=%s, want recebido (never auto-validated)", refreshed.Status)
	}
	validateReq(t, f.firmA, f.adminA, &refreshed, doc)
	results := reqResults(t, f.firmA, req.ID)
	if len(results) != 2 {
		t.Fatalf("results=%d, want 2", len(results))
	}
	assertResultsAppendOnlyTrigger(t, f.firmA, results[0].ID)
	confirmRequirementAndCheckTool(t, f, req.ID)
}

func assertResultsAppendOnlyTrigger(t *testing.T, firm *tests.Firm, resID int64) {
	t.Helper()

	errUpd := db.Transaction(firm.Client.Context(), func(ctx context.Context) error {
		_, e := db.Exec(ctx, "UPDATE document_validation_results SET outcome = 'error' WHERE id = ?", resID)
		return e
	})
	errDel := db.Transaction(firm.Client.Context(), func(ctx context.Context) error {
		_, e := db.Exec(ctx, "DELETE FROM document_validation_results WHERE id = ?", resID)
		return e
	})
	if errUpd == nil || errDel == nil {
		t.Fatalf("append-only trigger failed: upd=%v del=%v", errUpd, errDel)
	}
}

func confirmRequirementAndCheckTool(t *testing.T, f docValFixture, reqID int64) {
	t.Helper()

	f.adminA.Client().WithoutRedirects().PostJSON(reqPath(f.legalCase.ID, fmt.Sprintf("/%d/decisao", reqID)), map[string]any{
		"status": "validado", "notes": "Conferido pela equipe.",
	}).AssertFound()
	decided := reloadReq(t, f.firmA, reqID)
	if decided.Status != "validado" || decided.ReviewedByID == nil || *decided.ReviewedByID != f.adminA.User.ID || decided.ReviewedAt == nil {
		t.Fatalf("decided = %+v", decided)
	}
	toolOut, err := docvalidation.InspectCaseRequirements(f.firmA.Client.Context(), &f.adminA.User, f.firmA.Model.ID, f.legalCase.ID)
	if err != nil || toolOut.Outcome != "ok" || len(toolOut.Requirements) == 0 || toolOut.Requirements[0].Status != "validado" {
		t.Fatalf("toolOut = %+v (%v)", toolOut, err)
	}
}

func TestScrubsOnSealingErasureContactErasureAndMemberRemoval(t *testing.T) {
	t.Parallel()

	f := newDocValFixture(t, true, withValidationGemini())
	services.From(f.firmA.Client.Context()).DocumentValidator = newScriptedDocProvider()
	departing := f.firmA.Admin()
	doc := createCaseDoc(t, f.firmA, f.adminA, f.legalCase.ID, f.contact.ID, "Doc")
	req := seedCustomReqRow(t, f.firmA, f.legalCase.ID, f.contact.ID, "Exigência sensível", "comprovante_residencia", "pendente", &doc.ID, &departing.User.ID, "Nota do colaborador")
	validateReq(t, f.firmA, departing, &req, &doc)

	assertMemberRemovalScrubsNotes(t, f, departing.User.ID, req.ID)
	assertSealAndCaseErasureScrub(t, f, req.ID)
	assertContactErasureScrubs(t, f, doc.ID)
}

func assertMemberRemovalScrubsNotes(t *testing.T, f docValFixture, departingID, reqID int64) {
	t.Helper()

	fatal(t, docvalidation.ScrubForMember(f.firmA.Client.Context(), f.firmA.Model.ID, departingID, "[removido]"))
	after := reloadReq(t, f.firmA, reqID)
	if after.ReviewNotesEncrypted == nil || after.ReviewNotesEncrypted.Value != "[removido]" {
		t.Fatalf("notes = %+v, want [removido]", after.ReviewNotesEncrypted)
	}
	results := reqResults(t, f.firmA, reqID)
	if len(results) == 0 || results[0].SummaryEncrypted == nil || results[0].SummaryEncrypted.Value == "[removido]" {
		t.Fatalf("findings must survive member removal: %+v", results)
	}
}

func assertSealAndCaseErasureScrub(t *testing.T, f docValFixture, reqID int64) {
	t.Helper()

	fatal(t, legalcase.Seal(f.firmA.Client.Context(), &f.legalCase, f.adminA.User.ID))
	sealedReq := reloadReq(t, f.firmA, reqID)
	sealedRes := reqResults(t, f.firmA, reqID)
	if sealedReq.LabelEncrypted.Value != "[sigiloso]" || sealedRes[0].SummaryEncrypted.Value != "[sigiloso]" || sealedRes[0].DetectedIssueDate != nil {
		t.Fatalf("seal scrub failed: req=%q res=%+v", sealedReq.LabelEncrypted.Value, sealedRes[0])
	}
	f.firmA.Client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()
	_, err := db.Exec(f.firmA.Client.Context(), "UPDATE legal_cases SET status = 'closed', closed_on = '2020-01-01' WHERE firm_id = ? AND id = ?", f.firmA.Model.ID, f.legalCase.ID)
	fatal(t, err)
	_, err = vault.PurgeCase(f.firmA.Client.Context(), date.Of(tests.At(t, "2026-12-06")), &f.legalCase)
	fatal(t, err)
	if afterErase := reloadReq(t, f.firmA, reqID); afterErase.LabelEncrypted.Value != "[eliminado]" {
		t.Fatalf("case erase scrub failed: %q", afterErase.LabelEncrypted.Value)
	}
}

func assertContactErasureScrubs(t *testing.T, f docValFixture, docID int64) {
	t.Helper()

	lead := f.firmA.Contact(func(c *models.Contact) { c.Name = "Lead Apagado" })
	leadReq := seedCustomReqRow(t, f.firmA, f.legalCase.ID, lead.ID, "RG do lead", "rg_cnh", "recebido", &docID, nil, "")
	seedSimpleResult(t, f.firmA, leadReq.ID, docID, f.adminA.User.ID, "Resumo do lead")
	fatal(t, db.Transaction(f.firmA.Client.Context(), func(ctx context.Context) error {
		return docvalidation.ScrubForContact(ctx, f.firmA.Model.ID, lead.ID, true, "[eliminado]")
	}))
	if _, err := model.Find[models.DocumentRequirement](f.firmA.Client.Context(), leadReq.ID); err == nil {
		t.Fatal("lead requirement must be deleted on lead erasure")
	}
	assertClientContactErasureScrubs(t, f, docID)
}

func assertClientContactErasureScrubs(t *testing.T, f docValFixture, docID int64) {
	t.Helper()

	clientReq := seedCustomReqRow(t, f.firmA, f.legalCase.ID, f.contact.ID, "RG do cliente", "rg_cnh", "recebido", &docID, nil, "Nota do cliente")
	clientRes := seedSimpleResult(t, f.firmA, clientReq.ID, docID, f.adminA.User.ID, "Resumo pessoal")
	fatal(t, db.Transaction(f.firmA.Client.Context(), func(ctx context.Context) error {
		return docvalidation.ScrubForContact(ctx, f.firmA.Model.ID, f.contact.ID, false, "[eliminado]")
	}))
	afterReq := reloadReq(t, f.firmA, clientReq.ID)
	afterRes, err := model.Find[models.DocumentValidationResult](f.firmA.Client.Context(), clientRes.ID)
	fatal(t, err)
	if afterReq.LabelEncrypted.Value != "[eliminado]" || afterReq.ReviewNotesEncrypted.Value != "[eliminado]" ||
		afterRes.SummaryEncrypted.Value != "[eliminado]" || afterRes.DetectedIssueDate != nil {
		t.Fatalf("client scrub failed: req=%+v res=%+v", afterReq, afterRes)
	}
}

func TestNeverStuckInEmValidacaoStaleJobGuardAndBoundedOutput(t *testing.T) {
	t.Parallel()

	f := newDocValFixture(t, true, withValidationGemini())
	req := createDocReq(t, f.firmA, f.legalCase.ID, f.contact.ID, f.adminA.User.ID, "CNH", "rg_cnh", nil)
	docA := createCaseDoc(t, f.firmA, f.adminA, f.legalCase.ID, f.contact.ID, "Doc A")
	docB := createCaseDoc(t, f.firmA, f.adminA, f.legalCase.ID, f.contact.ID, "Doc B")

	assertErrorAndOversizedNeverStuck(t, f, &req, &docA)
	assertStaleJobAndStaffDecisionPreserved(t, f, req.ID, &docA, &docB)
	assertSoftDeletedDocMarksAttention(t, f, req.ID, &docA)
}

func assertErrorAndOversizedNeverStuck(t *testing.T, f docValFixture, req *models.DocumentRequirement, docA *models.VaultDocument) {
	t.Helper()

	services.From(f.firmA.Client.Context()).DocumentValidator = newScriptedDocProvider(scriptedDocResult{err: errors.New("timeout")})
	validateReq(t, f.firmA, f.adminA, req, docA)
	if afterErr := reloadReq(t, f.firmA, req.ID); afterErr.Status != "requer_atencao" {
		t.Fatalf("after provider err status = %s, want requer_atencao", afterErr.Status)
	}
	oversized := strings.Repeat("x", docvalidation.MaxModelOutputBytes+100)
	services.From(f.firmA.Client.Context()).DocumentValidator = newScriptedDocProvider(scriptedDocResult{comp: docvalidation.Completion{Content: oversized}})
	afterErr := reloadReq(t, f.firmA, req.ID)
	validateReq(t, f.firmA, f.adminA, &afterErr, docA)
	if afterOver := reloadReq(t, f.firmA, req.ID); afterOver.Status != "requer_atencao" {
		t.Fatalf("after oversized status = %s, want requer_atencao", afterOver.Status)
	}
}

func assertStaleJobAndStaffDecisionPreserved(t *testing.T, f docValFixture, reqID int64, docA, docB *models.VaultDocument) {
	t.Helper()

	ctx, today := f.firmA.Client.Context(), date.Of(tests.At(t, "2026-12-06"))
	okProv := newScriptedDocProvider()
	staleA := reloadReq(t, f.firmA, reqID)
	staleA.VaultDocumentID, staleA.Status = &docA.ID, "em_validacao"
	_, err := db.Exec(ctx, "UPDATE document_requirements SET vault_document_id = ?, status = 'recebido' WHERE id = ?", docB.ID, reqID)
	fatal(t, err)
	fatal(t, docvalidation.ExecuteValidation(ctx, okProv, &f.adminA.User, &staleA, docA, today))
	if stillB := reloadReq(t, f.firmA, reqID); *stillB.VaultDocumentID != docB.ID || stillB.Status != "recebido" {
		t.Fatalf("stale job overwrote B: %+v", stillB)
	}
	assertStaffDecisionNotOverwritten(t, f, reqID, &staleA, docB)
}

func assertStaffDecisionNotOverwritten(t *testing.T, f docValFixture, reqID int64, stale *models.DocumentRequirement, docB *models.VaultDocument) {
	t.Helper()

	ctx, today := f.firmA.Client.Context(), date.Of(tests.At(t, "2026-12-06"))
	_, err := db.Exec(ctx, "UPDATE document_requirements SET status = 'validado' WHERE id = ?", reqID)
	fatal(t, err)
	staleB := *stale
	staleB.VaultDocumentID = &docB.ID
	fatal(t, docvalidation.ExecuteValidation(ctx, newScriptedDocProvider(), &f.adminA.User, &staleB, docB, today))
	if stillVal := reloadReq(t, f.firmA, reqID); stillVal.Status != "validado" {
		t.Fatalf("late job overwrote staff validado: %s", stillVal.Status)
	}
}

func assertSoftDeletedDocMarksAttention(t *testing.T, f docValFixture, reqID int64, docA *models.VaultDocument) {
	t.Helper()

	ctx, today := f.firmA.Client.Context(), date.Of(tests.At(t, "2026-12-06"))
	_, err := db.Exec(ctx, "UPDATE document_requirements SET vault_document_id = ?, status = 'em_validacao' WHERE id = ?", docA.ID, reqID)
	fatal(t, err)
	_, err = db.Exec(ctx, "UPDATE vault_documents SET deleted_at = now() WHERE id = ?", docA.ID)
	fatal(t, err)
	reqDel := reloadReq(t, f.firmA, reqID)
	docDel := reloadVaultDoc(t, f.firmA, docA.ID)
	fatal(t, docvalidation.ExecuteValidation(ctx, newScriptedDocProvider(), &f.adminA.User, &reqDel, &docDel, today))
	if afterDel := reloadReq(t, f.firmA, reqID); afterDel.Status != "requer_atencao" {
		t.Fatalf("soft-deleted doc status = %s, want requer_atencao", afterDel.Status)
	}
}

func TestTheDocumentRequirementRoutesObeyTheSecurityMatrix(t *testing.T) {
	t.Parallel()

	f := newDocValFixture(t, false)
	allowed := f.firmA.UserWith(policies.PermissionValidateDocuments, policies.PermissionCasesView)
	docOnly := f.firmA.UserWith(policies.PermissionValidateDocuments)
	assertDocReqStoreMatrix(t, f, allowed, docOnly)
	assertDocReqDecideMatrix(t, f, allowed, docOnly)
}

func assertDocReqStoreMatrix(t *testing.T, f docValFixture, allowed, docOnly *tests.Member) {
	t.Helper()

	path := reqPath(f.legalCase.ID, "")
	body := map[string]any{"label": "RG", "expected_kind": "rg_cnh", "contact_id": f.contact.ID}
	tests.JSON(f.firmA.Guest()).PostJSON(path, body).AssertUnauthorized()
	tests.AssertForbidden(t, tests.JSON(f.staffA.Client()).PostJSON(path, body))
	tests.JSON(docOnly.Client()).PostJSON(path, body).AssertNotFound()
	tests.AssertNotFound(t,
		tests.JSON(f.adminB.Client()).PostJSON(path, body),
		tests.JSON(f.adminB.Client()).PostJSON(reqPath(999999999, ""), body),
	)
	allowed.Client().WithoutRedirects().PostJSON(path, body).AssertFound()
}

func assertDocReqDecideMatrix(t *testing.T, f docValFixture, allowed, docOnly *tests.Member) {
	t.Helper()

	req := createDocReq(t, f.firmA, f.legalCase.ID, f.contact.ID, f.adminA.User.ID, "RG", "rg_cnh", nil)
	path := reqPath(f.legalCase.ID, fmt.Sprintf("/%d/decisao", req.ID))
	body := map[string]any{"status": "validado"}
	tests.JSON(f.firmA.Guest()).PostJSON(path, body).AssertUnauthorized()
	tests.AssertForbidden(t, tests.JSON(f.staffA.Client()).PostJSON(path, body))
	tests.JSON(docOnly.Client()).PostJSON(path, body).AssertNotFound()
	tests.AssertNotFound(t,
		tests.JSON(f.adminB.Client()).PostJSON(path, body),
		tests.JSON(f.adminB.Client()).PostJSON(reqPath(f.legalCase.ID, "/999999999/decisao"), body),
	)
	allowed.Client().WithoutRedirects().PostJSON(path, body).AssertFound()
}
