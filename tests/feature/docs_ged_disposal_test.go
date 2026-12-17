package feature_test

import (
	"bytes"
	"context"
	"fmt"
	"net/http"
	"strings"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/sealed"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestRetentionPolicyFloorCaseCloseLegalHoldAndTwoPersonDisposal(t *testing.T) {
	t.Parallel()

	f := newGedFixture(t)
	assertRetentionPolicyFloor(t, f.admin)
	legalCase := f.firm.Case(func(c *models.LegalCase) { c.Status = "active" })
	caseDoc := f.firm.VaultDocument("Prova do Processo", f.admin, gedPDFv1, func(in *vault.NewDocument) {
		in.Kind, in.LegalCaseID, in.RecordUpload = "evidence", &legalCase.ID, true
	})
	if caseDoc.RetentionEndsOn != nil {
		t.Fatalf("active case doc should have nil retention_ends_on, got %v", caseDoc.RetentionEndsOn)
	}
	recomputeClosedCase2020(t, f.firm, legalCase.ID, caseDoc.ID)
	exerciseHoldAndTwoPersonDisposal(t, f, caseDoc.ID, caseDoc.StoragePath)
}

func assertRetentionPolicyFloor(t *testing.T, admin *tests.Member) {
	t.Helper()

	bad := tests.JSON(admin.Client()).PostJSON(disposalPath+"/politicas", map[string]any{"document_kind": "contract", "retention_years": 2})
	tests.AssertValidation422(t, bad, "retention_years")
	admin.Client().WithoutRedirects().PostJSON(disposalPath+"/politicas", map[string]any{"document_kind": "contract", "retention_years": 7}).AssertFound()
}

func recomputeClosedCase2020(t *testing.T, firm *tests.Firm, caseID, docID int64) {
	t.Helper()

	closedOn := date.Of(tests.At(t, "2020-01-10"))
	err := db.Transaction(firm.Client.Context(), func(ctx context.Context) error {
		if _, e := db.Exec(ctx, "UPDATE legal_cases SET status = 'closed', closed_on = ? WHERE firm_id = ? AND id = ?", closedOn, firm.Model.ID, caseID); e != nil {
			return e
		}
		return vault.RecomputeCaseRetention(ctx, firm.Model.ID, caseID, "closed", &closedOn)
	})
	if err != nil {
		t.Fatal(err)
	}
	refreshed := reloadVaultDoc(t, firm, docID)
	if refreshed.RetentionEndsOn == nil || refreshed.RetentionEndsOn.String() != "2025-01-10" {
		t.Fatalf("retention_ends_on = %v, want 2025-01-10", refreshed.RetentionEndsOn)
	}
}

func exerciseHoldAndTwoPersonDisposal(t *testing.T, f gedFixture, docID int64, oldPath string) {
	t.Helper()

	toggleHoldAndVerifyBlock(t, f, docID)
	f.admin.Client().WithoutRedirects().PostJSON(disposalPath+"/solicitar", map[string]any{
		"document_ids": []int64{docID}, "reason": "Eliminação ordinária após 5 anos",
	}).AssertFound()
	reqID := latestDisposalReqID(t, f.firm)
	tests.AssertValidation422(t, tests.JSON(f.admin.Client()).PostJSON(fmt.Sprintf("%s/%d/aprovar", disposalPath, reqID), map[string]any{"expected_revision": 1}), "sod")
	assertActivityExists(t, f.firm, "sod.refused", "VaultDisposalRequest", reqID)
	tests.JSON(f.secondAdmin.Client()).PostJSON(fmt.Sprintf("%s/%d/aprovar", disposalPath, reqID), map[string]any{"expected_revision": 0}).AssertStatus(http.StatusConflict)
	f.secondAdmin.Client().WithoutRedirects().PostJSON(fmt.Sprintf("%s/%d/aprovar", disposalPath, reqID), map[string]any{
		"expected_revision": 1, "decision_note": "Conferido e aprovado",
	}).AssertFound()
	assertDisposalTermAndErasure(t, f, docID, reqID, oldPath)
}

func toggleHoldAndVerifyBlock(t *testing.T, f gedFixture, docID int64) {
	t.Helper()

	holdPath := fmt.Sprintf("%s/%d/bloqueio-legal", vaultDocsPath, docID)
	doc := reloadVaultDoc(t, f.firm, docID)
	f.admin.Client().WithoutRedirects().PostJSON(holdPath, map[string]any{"hold": true, "expected_revision": doc.Revision, "reason": "Ação rescisória em curso"}).AssertFound()
	tests.AssertValidation422(t, tests.JSON(f.admin.Client()).PostJSON(disposalPath+"/solicitar", map[string]any{"document_ids": []int64{docID}, "reason": "Prazo encerrado"}), "document_ids")
	held := reloadVaultDoc(t, f.firm, docID)
	f.admin.Client().WithoutRedirects().PostJSON(holdPath, map[string]any{"hold": false, "expected_revision": held.Revision}).AssertFound()
}

func assertDisposalTermAndErasure(t *testing.T, f gedFixture, docID, reqID int64, oldPath string) {
	t.Helper()

	term, err := model.Query[models.VaultDisposalTerm]().WhereEq("firm_id", f.firm.Model.ID).First(f.firm.Client.Context())
	if err != nil || term.DisposalRequestID != reqID {
		t.Fatalf("disposal term = %+v (%v)", term, err)
	}
	f.firm.Client.Disk(vault.DiskName).AssertMissing(oldPath)
	disposed := reloadVaultDoc(t, f.firm, docID)
	if disposed.LifecycleState != models.StateDescartado || disposed.ErasedAt == nil {
		t.Fatalf("disposed = %+v", disposed)
	}
	logs, err := model.Query[models.VaultDocumentLifecycleLog]().WhereEq("firm_id", f.firm.Model.ID).WhereEq("document_id", docID).Get(f.firm.Client.Context())
	if err != nil || !hasStateLog(logs, models.StateDescartado) {
		t.Fatalf("missing descartado lifecycle log: %+v (%v)", logs, err)
	}
}

func hasStateLog(logs []models.VaultDocumentLifecycleLog, state string) bool {
	for _, l := range logs {
		if l.ToState == state {
			return true
		}
	}

	return false
}

func TestDisposedDocumentsIgnoreDigitizationAndIntegrityUpdates(t *testing.T) {
	t.Parallel()

	f := newGedFixture(t)
	doc := mustStoreGedDoc(t, f.firm, f.admin, "Doc Descartado", "other", gedPDFv1)
	setDocLifecycle(t, f.firm, doc.ID, models.StateDescartado, false)
	_, err := db.Exec(f.firm.Client.Context(), "UPDATE vault_documents SET erased_at = now() WHERE firm_id = ? AND id = ?", f.firm.Model.ID, doc.ID)
	fatal(t, err)
	digAt := date.Of(tests.At(t, "2026-12-01"))
	fatal(t, vault.SaveDigitizationMetadata(f.firm.Client.Context(), f.firm.Model.ID, doc.ID, vault.DigitizationInput{
		Origin: models.OriginDigitalizado, DigitizedAt: &digAt, ByName: "Teste", DocumentType: "Prova", Process: "Scanner",
	}))
	disposed := reloadVaultDoc(t, f.firm, doc.ID)
	_, _ = vault.VerifyIntegrity(f.firm.Client.Context(), f.firm.Model.ID, &disposed, f.admin.User.ID)
	still := reloadVaultDoc(t, f.firm, doc.ID)
	if still.LifecycleState != models.StateDescartado || still.DigitizedAt != nil || still.LastIntegrityStatus != nil {
		t.Fatalf("disposed doc mutated: %+v", still)
	}
}

func TestDueDocumentsRedactInaccessibleConfidencialAndSigilosoTitles(t *testing.T) {
	t.Parallel()

	f := newGedFixture(t)
	disposalUser := f.firm.UserWith(policies.PermissionVaultDispose, policies.PermissionVaultView)
	confTitle, sealedTitle := "Segredo Confidencial Ultrassecreto", "Segredo Sigiloso Absoluto"
	confDoc := seedDueRestrictedDoc(t, f, confTitle, "confidencial")
	sealedDoc := seedDueRestrictedDoc(t, f, sealedTitle, "sigiloso")
	assertRedactedDueItemsAndPage(t, f.firm, disposalUser, []int64{confDoc.ID, sealedDoc.ID}, []string{confTitle, sealedTitle})
}

func seedDueRestrictedDoc(t *testing.T, f gedFixture, title, level string) models.VaultDocument {
	t.Helper()

	doc := mustStoreGedDoc(t, f.firm, f.admin, title, "other", gedPDFv1)
	if _, err := db.Exec(f.firm.Client.Context(), "UPDATE vault_documents SET confidentiality_level = ?, retention_ends_on = '2024-01-01' WHERE firm_id = ? AND id = ?", level, f.firm.Model.ID, doc.ID); err != nil {
		t.Fatal(err)
	}

	return doc
}

func assertRedactedDueItemsAndPage(t *testing.T, firm *tests.Firm, user *tests.Member, docIDs []int64, secretTitles []string) {
	t.Helper()

	due, err := vault.ListDueDocuments(firm.Client.Context(), firm.Model.ID, user.User.ID, date.Of(tests.At(t, "2026-12-06")))
	if err != nil {
		t.Fatal(err)
	}
	page := user.Client().Get(disposalPath).AssertOK()
	for i, docID := range docIDs {
		assertDueDocRedacted(t, due, page.Body, docID, secretTitles[i])
	}
}

func assertDueDocRedacted(t *testing.T, due []vault.DueDocumentItem, pageBody string, docID int64, secretTitle string) {
	t.Helper()

	want := fmt.Sprintf("Documento restrito #%d", docID)
	found := false
	for _, d := range due {
		if d.ID == docID && d.Title == want {
			found = true
		}
	}
	if !found || strings.Contains(pageBody, secretTitle) || !strings.Contains(pageBody, want) {
		t.Fatalf("redaction mismatch for #%d: found=%v page=%q", docID, found, pageBody)
	}
}

func TestSmallFirmSingleApproverLogsSodSmallFirmRelaxed(t *testing.T) {
	t.Parallel()

	f := newGedFixture(t)
	doc := mustStoreGedDoc(t, f.foreign, f.foreignAdmin, "Minuta Solo", "contract", gedPDFv1)
	_, err := db.Exec(f.foreign.Client.Context(), "UPDATE vault_documents SET lifecycle_state = 'em_revisao', draft_author_id = ? WHERE firm_id = ? AND id = ?", f.foreignAdmin.User.ID, f.foreign.Model.ID, doc.ID)
	fatal(t, err)
	_, err = vault.TransitionDocument(f.foreign.Client.Context(), f.foreign.Model.ID, doc.ID, f.foreignAdmin.User.ID, vault.TransitionInput{
		ToState: models.StateAprovado, ExpectedRevision: doc.Revision,
	})
	fatal(t, err)
	logged, err := db.SelectOne[bool](f.foreign.Client.Context(),
		"SELECT EXISTS(SELECT 1 FROM activity_log WHERE firm_id = ? AND action = 'sod.small_firm_relaxed' AND subject_id = ?)",
		f.foreign.Model.ID, doc.ID)
	if err != nil || !logged {
		t.Fatalf("expected sod.small_firm_relaxed log, got %v (%v)", logged, err)
	}
}

func TestRotateKeysPreservesMultiversionTitlesAndContent(t *testing.T) {
	// Serial: rotation disables triggers (table locks) and would deadlock parallel tests.

	client, old, current := vaultRotationClient(t)
	firm := tests.FirmIn(t, client)
	admin := firm.Admin()
	doc := mustStoreGedDoc(t, firm, admin, "Documento Rotação", "contract", gedPDFv1)
	v2, err := vault.UploadNewVersion(client.Context(), firm.Model.ID, doc.ID, admin.User.ID, doc.Revision, gedPDFv2, ptrStrTest("Segunda versão"))
	if err != nil || v2.VersionNumber != 2 {
		t.Fatalf("UploadNewVersion = %+v (%v)", v2, err)
	}
	rewrapDocAndVersionsWithOldKey(t, client.Context(), old, firm.Model.ID, doc.ID)
	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()
	assertMultiversionAfterRotation(t, client.Context(), current, firm.Model.ID, doc.ID)
}

func vaultRotationClient(t *testing.T) (*laraveltest.Client, *crypt.Encrypter, *crypt.Encrypter) {
	t.Helper()

	client := tests.New(t, laraveltest.Env(map[string]string{
		"APP_KEY": currentKey, "APP_PREVIOUS_KEYS": previousKey, "APP_CIPHER": "aes-256-gcm",
	}), withVaultDisks())
	c, err := crypt.ParseCipher("aes-256-gcm")
	fatal(t, err)
	old, err := crypt.New(previousKey, c)
	fatal(t, err)
	current, err := crypt.New(currentKey, c)
	fatal(t, err)

	return client, old, current
}

func rewrapDocAndVersionsWithOldKey(t *testing.T, ctx context.Context, old *crypt.Encrypter, firmID, docID int64) {
	t.Helper()

	doc, err := model.Find[models.VaultDocument](ctx, docID)
	fatal(t, err)
	rewrapRowKey(t, ctx, old, firmID, docID, "vault_documents", docID, doc.DataKeyEncrypted)
	vers, err := model.Query[models.VaultDocumentVersion]().WhereEq("firm_id", firmID).WhereEq("document_id", docID).Get(ctx)
	fatal(t, err)
	for _, v := range vers {
		rewrapRowKey(t, ctx, old, firmID, docID, "vault_document_versions", v.ID, v.DataKeyEncrypted)
	}
}

func rewrapRowKey(t *testing.T, ctx context.Context, old *crypt.Encrypter, firmID, docID int64, table string, rowID int64, wrapped string) {
	t.Helper()

	appKeys, err := sealed.AppKeys(ctx)
	fatal(t, err)
	dk, _, err := sealed.UnwrapDataKey(appKeys, firmID, docID, wrapped)
	fatal(t, err)
	oldWrapped, err := sealed.WrapDataKey(old.Keys(), firmID, docID, &dk)
	fatal(t, err)
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.vault_key_rotation', 'on', true)"); err != nil {
		t.Fatal(err)
	}
	_, err = db.Exec(ctx, "UPDATE "+table+" SET data_key_encrypted = ? WHERE firm_id = ? AND id = ?", oldWrapped, firmID, rowID)
	fatal(t, err)
}

func assertMultiversionAfterRotation(t *testing.T, ctx context.Context, current *crypt.Encrypter, firmID, docID int64) {
	t.Helper()

	after, err := model.Find[models.VaultDocument](ctx, docID)
	fatal(t, err)
	if title, err := vault.Title(ctx, &after); err != nil || title != "Documento Rotação" {
		t.Fatalf("title = %q (%v)", title, err)
	}
	if plain, err := vault.Contents(ctx, &after); err != nil || !bytes.Equal(plain, gedPDFv2) {
		t.Fatalf("v2 contents = %v", err)
	}
	v1, err := model.Query[models.VaultDocumentVersion]().WhereEq("firm_id", firmID).WhereEq("document_id", docID).WhereEq("version_number", 1).First(ctx)
	fatal(t, err)
	if plain, err := vault.ReadVersionBytes(ctx, &v1); err != nil || !bytes.Equal(plain, gedPDFv1) {
		t.Fatalf("v1 contents = %v", err)
	}
	assertKeyOpenedByCurrentOnly(t, current, firmID, docID, after.DataKeyEncrypted)
}

func assertKeyOpenedByCurrentOnly(t *testing.T, current *crypt.Encrypter, firmID, docID int64, wrapped string) {
	t.Helper()

	if _, prev, err := sealed.UnwrapDataKey(current.Keys(), firmID, docID, wrapped); err != nil || prev {
		t.Fatalf("expected current key alone to open wrapped data key, prev=%v err=%v", prev, err)
	}
}

func TestTheGedAndDisposalRoutesObeyTheSecurityMatrix(t *testing.T) {
	opt := []laraveltest.Option{withVaultDisks()}
	tests.RunSecurityMatrix(t, []tests.Endpoint{
		{Name: "ged lifecycle cycle", Method: tests.MethodPost, Path: vaultDocsPath + "/{id}/ciclo", Permission: policies.PermissionVaultLifecycle, Create: createGedCycleTarget, With: opt},
		{Name: "ged verify integrity", Method: tests.MethodPost, Path: vaultDocsPath + "/{id}/verificar-integridade", Permission: policies.PermissionVaultView, Create: createMatrixDoc, With: opt},
		{Name: "ged legal hold", Method: tests.MethodPost, Path: vaultDocsPath + "/{id}/bloqueio-legal", Permission: policies.PermissionVaultLifecycle, Create: createLegalHoldTarget, With: opt},
		{Name: "disposal index", Method: tests.MethodGet, Path: disposalPath, Permission: policies.PermissionVaultDispose, With: opt},
		{Name: "disposal policy update", Method: tests.MethodPost, Path: disposalPath + "/politicas", Permission: policies.PermissionVaultDispose, With: opt},
	})
}

func createGedCycleTarget(_ testing.TB, firm *tests.Firm) tests.Target {
	doc := firm.VaultDocument("Ciclo Matriz", firm.Admin(), gedPDFv1)

	return tests.Target{ID: doc.ID, Body: map[string]any{"to_state": models.StateRetencao, "expected_revision": doc.Revision}}
}

func createLegalHoldTarget(_ testing.TB, firm *tests.Firm) tests.Target {
	doc := firm.VaultDocument("Hold Matriz", firm.Admin(), gedPDFv1)

	return tests.Target{ID: doc.ID, Body: map[string]any{"hold": true, "expected_revision": doc.Revision, "reason": "Bloqueio"}}
}

func ptrStrTest(s string) *string { return &s }
