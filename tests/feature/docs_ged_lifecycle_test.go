package feature_test

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"net/http"
	"net/url"
	"strconv"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sod"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestLifecycleTransitionsReviewGateOutsideSigningAndTerminalRejection(t *testing.T) {
	t.Parallel()

	f := newGedFixture(t)
	doc := mustStoreGedDoc(t, f.firm, f.admin, "Minuta de Contrato", "contract", gedPDFv1)
	if doc.LifecycleState != models.StateArquivado || doc.CurrentVersionNumber != 1 {
		t.Fatalf("initial state=%s ver=%d", doc.LifecycleState, doc.CurrentVersionNumber)
	}
	setDocLifecycle(t, f.firm, doc.ID, models.StateSolicitado, true)

	assertReviewGateAndSoD(t, f, doc.ID, doc.Revision)
	assertSigningStaleAndTerminalTransitions(t, f, doc.ID)
	assertSoDOverrideAllowsAuthorApproval(t, f)
}

func assertReviewGateAndSoD(t *testing.T, f gedFixture, docID, rev int64) {
	t.Helper()

	tests.AssertValidation422(t, postCycleJSON(f.admin, docID, map[string]any{"to_state": models.StateArquivado, "expected_revision": rev}), "lifecycle_state")
	postCycleRedirect(f.admin, docID, map[string]any{"to_state": models.StateRascunho, "expected_revision": rev}).AssertFound()
	tests.AssertValidation422(t, postCycleJSON(f.secondAdmin, docID, map[string]any{"to_state": models.StateAprovado, "expected_revision": 2}), "lifecycle_state")
	postCycleRedirect(f.admin, docID, map[string]any{"to_state": models.StateEmRevisao, "expected_revision": 2}).AssertFound()
	tests.AssertValidation422(t, postCycleJSON(f.admin, docID, map[string]any{"to_state": models.StateAprovado, "expected_revision": 3}), "lifecycle_state")
	assertActivityExists(t, f.firm, "sod.refused", "VaultDocument", docID)
	postCycleRedirect(f.secondAdmin, docID, map[string]any{"to_state": models.StateAprovado, "expected_revision": 3}).AssertFound()
	postCycleRedirect(f.secondAdmin, docID, map[string]any{"to_state": models.StateEmAssinatura, "expected_revision": 4}).AssertFound()
}

func assertActivityExists(t *testing.T, firm *tests.Firm, action, subjectType string, subjectID int64) {
	t.Helper()

	logged, err := db.SelectOne[bool](firm.Client.Context(),
		"SELECT EXISTS(SELECT 1 FROM activity_log WHERE firm_id = ? AND action = ? AND subject_type = ? AND subject_id = ?)",
		firm.Model.ID, action, subjectType, subjectID)
	if err != nil || !logged {
		t.Fatalf("expected %s log on %s#%d, got %v (%v)", action, subjectType, subjectID, logged, err)
	}
}

func assertSigningStaleAndTerminalTransitions(t *testing.T, f gedFixture, docID int64) {
	t.Helper()

	tests.AssertValidation422(t, postCycleJSON(f.secondAdmin, docID, map[string]any{"to_state": models.StateAssinado, "expected_revision": 5, "outside_platform_signed": true}), "reason")
	postCycleRedirect(f.secondAdmin, docID, map[string]any{"to_state": models.StateAssinado, "expected_revision": 5, "outside_platform_signed": true, "reason": "Assinado presencialmente no cartório"}).AssertFound()
	postCycleJSON(f.secondAdmin, docID, map[string]any{"to_state": models.StateArquivado, "expected_revision": 5}).AssertStatus(http.StatusConflict)
	tests.AssertValidation422(t, postCycleJSON(f.secondAdmin, docID, map[string]any{"to_state": models.StateDescartado, "expected_revision": 6}), "lifecycle_state")
	postCycleRedirect(f.secondAdmin, docID, map[string]any{"to_state": models.StateArquivado, "expected_revision": 6}).AssertFound()
	assertLifecycleLogAppendOnlyAndTerminal(t, f, docID)
}

func assertLifecycleLogAppendOnlyAndTerminal(t *testing.T, f gedFixture, docID int64) {
	t.Helper()

	err := db.Transaction(f.firm.Client.Context(), func(ctx context.Context) error {
		_, e := db.Exec(ctx, "UPDATE vault_document_lifecycle_logs SET to_state = 'rascunho' WHERE firm_id = ? AND document_id = ?", f.firm.Model.ID, docID)
		return e
	})
	if err == nil {
		t.Fatal("lifecycle logs must be append-only")
	}
	setDocLifecycle(t, f.firm, docID, models.StateDescartado, false)
	tests.AssertValidation422(t, postCycleJSON(f.secondAdmin, docID, map[string]any{"to_state": models.StateArquivado, "expected_revision": 7}), "lifecycle_state")
}

func assertSoDOverrideAllowsAuthorApproval(t *testing.T, f gedFixture) {
	t.Helper()

	if _, err := sod.RelaxRule(f.firm.Client.Context(), f.firm.Model.ID, f.admin.User.ID, sod.DocumentApprove, "Escritório em plantão com único aprovador disponível"); err != nil {
		t.Fatal(err)
	}
	doc2 := mustStoreGedDoc(t, f.firm, f.admin, "Rascunho com Override", "petition", gedPDFv1)
	setDocLifecycle(t, f.firm, doc2.ID, models.StateEmRevisao, false)
	_, err := db.Exec(f.firm.Client.Context(), "UPDATE vault_documents SET draft_author_id = ? WHERE firm_id = ? AND id = ?", f.admin.User.ID, f.firm.Model.ID, doc2.ID)
	if err != nil {
		t.Fatal(err)
	}
	updated, err := vault.TransitionDocument(f.firm.Client.Context(), f.firm.Model.ID, doc2.ID, f.admin.User.ID, vault.TransitionInput{
		ToState: models.StateAprovado, ExpectedRevision: doc2.Revision,
	})
	if err != nil || updated.LifecycleState != models.StateAprovado {
		t.Fatalf("updated = %+v (%v)", updated, err)
	}
}

func TestRequiresReviewCannotStartInArquivado(t *testing.T) {
	t.Parallel()

	f := newGedFixture(t)
	badForm := uploadForm("Doc Revisão Inválida", "contract", url.Values{"lifecycle_state": {models.StateArquivado}, "requires_review": {"true"}})
	res := tests.JSON(f.admin.Client()).Upload(vaultDocsPath, badForm, pdfUpload("rev.pdf", gedPDFv1))
	tests.AssertValidation422(t, res, "lifecycle_state")

	goodForm := uploadForm("Doc Revisão Rascunho", "contract", url.Values{"lifecycle_state": {models.StateRascunho}, "requires_review": {"true"}})
	f.admin.Client().WithoutRedirects().Upload(vaultDocsPath, goodForm, pdfUpload("rev.pdf", gedPDFv1)).AssertFound()
}

func TestVersioningRestoreIntegrityCheckAndTamperDetection(t *testing.T) {
	t.Parallel()

	f := newGedFixture(t)
	doc := mustStoreGedDoc(t, f.firm, f.admin, "Petição Versionada", "petition", gedPDFv1)
	uploadDocVersion(f.admin, doc.ID, doc.Revision, "Revisão de fatos", gedPDFv2, "v2.pdf").AssertFound()

	versions := docVersions(t, f.firm, doc.ID)
	assertTwoVersionsAndDownloadV1(t, f, doc.ID, versions)
	assertRestoreV1AndIntegrityCheck(t, f, doc.ID, versions[0].ID)
}

func assertTwoVersionsAndDownloadV1(t *testing.T, f gedFixture, docID int64, versions []models.VaultDocumentVersion) {
	t.Helper()

	s1, s2 := sha256.Sum256(gedPDFv1), sha256.Sum256(gedPDFv2)
	if len(versions) != 2 || versions[0].Sha256 != hex.EncodeToString(s1[:]) || versions[1].Sha256 != hex.EncodeToString(s2[:]) {
		t.Fatalf("unexpected versions: %+v", versions)
	}
	dl := f.admin.Client().Get(fmt.Sprintf("%s/%d/versoes/%d", vaultDocsPath, docID, versions[0].ID)).AssertOK()
	if dl.Body != string(gedPDFv1) {
		t.Fatalf("downloaded v1 mismatch: %q", dl.Body)
	}
}

func assertRestoreV1AndIntegrityCheck(t *testing.T, f gedFixture, docID, v1ID int64) {
	t.Helper()

	f.admin.Client().WithoutRedirects().PostJSON(fmt.Sprintf("%s/%d/versoes/%d/restaurar", vaultDocsPath, docID, v1ID), map[string]any{
		"expected_revision": 2, "change_note": "Voltando para versão inicial",
	}).AssertFound()
	after := reloadVaultDoc(t, f.firm, docID)
	if after.CurrentVersionNumber != 3 {
		t.Fatalf("current_version_number = %d, want 3", after.CurrentVersionNumber)
	}
	assertRestoredContentAndIntegrity(t, f, &after, v1ID)
}

func assertRestoredContentAndIntegrity(t *testing.T, f gedFixture, doc *models.VaultDocument, v1ID int64) {
	t.Helper()

	ctx := f.firm.Client.Context()
	if plain, err := vault.Contents(ctx, doc); err != nil || !bytes.Equal(plain, gedPDFv1) {
		t.Fatalf("restored contents = %v", err)
	}
	if title, err := vault.Title(ctx, doc); err != nil || title != "Petição Versionada" {
		t.Fatalf("title = %q (%v)", title, err)
	}
	versions := docVersions(t, f.firm, doc.ID)
	if len(versions) != 3 || versions[2].RestoredFromVersionID == nil || *versions[2].RestoredFromVersionID != v1ID {
		t.Fatalf("v3 restored_from_version_id = %+v", versions)
	}
	f.admin.Client().Get(vaultDocsPath).AssertOK()
	assertIntegrityPassAndTamperFail(t, f, doc.ID)
}

func assertIntegrityPassAndTamperFail(t *testing.T, f gedFixture, docID int64) {
	t.Helper()

	checkPath := fmt.Sprintf("%s/%d/verificar-integridade", vaultDocsPath, docID)
	f.admin.Client().WithoutRedirects().PostJSON(checkPath, map[string]any{}).AssertFound()
	checked := reloadVaultDoc(t, f.firm, docID)
	if checked.LastIntegrityStatus == nil || *checked.LastIntegrityStatus != "ok" {
		t.Fatalf("integrity status = %v, want ok", checked.LastIntegrityStatus)
	}
	if err := storage.Use(vault.DiskName).Put(f.firm.Client.Context(), checked.StoragePath, []byte("ACTAZVLT\x01tampered-bytes")); err != nil {
		t.Fatal(err)
	}
	tests.AssertValidation422(t, tests.JSON(f.admin.Client()).PostJSON(checkPath, map[string]any{}), "integrity")
	corrupted := reloadVaultDoc(t, f.firm, docID)
	if corrupted.LastIntegrityStatus == nil || *corrupted.LastIntegrityStatus != "corrupted" {
		t.Fatalf("corrupted status = %v, want corrupted", corrupted.LastIntegrityStatus)
	}
}

func TestDigitizationMetadataAndLgpdExportRespectSigiloso(t *testing.T) {
	t.Parallel()

	f := newGedFixture(t)
	contact := f.firm.Contact(func(c *models.Contact) { c.Name = "Titular Digitalizado" })
	badForm := uploadForm("Doc Sem Metadados", "contract", url.Values{"document_origin": {models.OriginDigitalizado}})
	tests.AssertValidation422(t, tests.JSON(f.admin.Client()).Upload(vaultDocsPath, badForm, pdfUpload("scan.pdf", gedPDFv1)), "digitized_at")

	goodForm := uploadForm("Contrato Digitalizado", "contract", url.Values{
		"contact_id": {strconv.FormatInt(contact.ID, 10)}, "document_origin": {models.OriginDigitalizado},
		"digitized_at": {"2026-12-01"}, "digitized_by_name": {"Maria Silva"},
		"digitization_document_type": {"Contrato de Honorários"}, "digitization_process": {"Scanner 300dpi colorido"},
	})
	f.admin.Client().WithoutRedirects().Upload(vaultDocsPath, goodForm, pdfUpload("scan.pdf", gedPDFv1)).AssertFound()
	assertExportExcludesSigiloso(t, f, contact.ID)
}

func assertExportExcludesSigiloso(t *testing.T, f gedFixture, contactID int64) {
	t.Helper()

	sig := f.firm.VaultDocument("Documento Sigiloso", f.admin, gedPDFv1, func(in *vault.NewDocument) {
		in.Kind, in.ContactID, in.RecordUpload = "evidence", &contactID, true
	})
	if _, err := db.Exec(f.firm.Client.Context(), "UPDATE vault_documents SET confidentiality_level = 'sigiloso' WHERE firm_id = ? AND id = ?", f.firm.Model.ID, sig.ID); err != nil {
		t.Fatal(err)
	}
	exported, err := vault.ExportContactVaultDocuments(f.firm.Client.Context(), f.firm.Model.ID, contactID)
	if err != nil || len(exported) != 1 || exported[0].DocumentOrigin != models.OriginDigitalizado {
		t.Fatalf("exported = %+v (%v)", exported, err)
	}
	if exported[0].DigitizationDocumentType == nil || *exported[0].DigitizationDocumentType != "Contrato de Honorários" {
		t.Fatalf("digitization_document_type = %v", exported[0].DigitizationDocumentType)
	}
}

func TestVersionReplacementStateGateAndReabrirTransition(t *testing.T) {
	t.Parallel()

	f := newGedFixture(t)
	doc := mustStoreGedDoc(t, f.firm, f.admin, "Documento Controlado", "contract", gedPDFv1)
	uploadDocVersion(f.admin, doc.ID, doc.Revision, "", gedPDFv2, "v2.pdf").AssertFound()
	d2 := reloadVaultDoc(t, f.firm, doc.ID)
	if d2.LifecycleState != models.StateArquivado {
		t.Fatalf("expected arquivado, got %s", d2.LifecycleState)
	}
	d3 := uploadWithReviewReopensToDraft(t, f, &d2)
	advanceAndVerifyVersionBlocked(t, f, &d3)
	reopenSignedAndUploadV4(t, f, doc.ID, d3.Revision+4)
}

func uploadWithReviewReopensToDraft(t *testing.T, f gedFixture, doc *models.VaultDocument) models.VaultDocument {
	t.Helper()

	if _, err := db.Exec(f.firm.Client.Context(), "UPDATE vault_documents SET requires_review = TRUE WHERE firm_id = ? AND id = ?", f.firm.Model.ID, doc.ID); err != nil {
		t.Fatal(err)
	}
	uploadDocVersion(f.admin, doc.ID, doc.Revision, "", gedPDFv1, "v3.pdf").AssertFound()
	d3 := reloadVaultDoc(t, f.firm, doc.ID)
	if d3.LifecycleState != models.StateRascunho {
		t.Fatalf("expected rascunho after review-gated upload, got %s", d3.LifecycleState)
	}

	return d3
}

func advanceAndVerifyVersionBlocked(t *testing.T, f gedFixture, d3 *models.VaultDocument) {
	t.Helper()

	postCycleRedirect(f.admin, d3.ID, map[string]any{"to_state": models.StateEmRevisao, "expected_revision": d3.Revision}).AssertFound()
	postCycleRedirect(f.secondAdmin, d3.ID, map[string]any{"to_state": models.StateAprovado, "expected_revision": d3.Revision + 1}).AssertFound()
	tests.AssertValidation422(t, uploadDocVersionJSON(f.admin, d3.ID, d3.Revision+2, gedPDFv2, "blocked.pdf"), "file")
	postCycleRedirect(f.secondAdmin, d3.ID, map[string]any{"to_state": models.StateEmAssinatura, "expected_revision": d3.Revision + 2}).AssertFound()
	tests.AssertValidation422(t, uploadDocVersionJSON(f.admin, d3.ID, d3.Revision+3, gedPDFv2, "blocked.pdf"), "file")
	postCycleRedirect(f.secondAdmin, d3.ID, map[string]any{"to_state": models.StateAssinado, "expected_revision": d3.Revision + 3, "outside_platform_signed": true, "reason": "Assinado em cartório"}).AssertFound()
	tests.AssertValidation422(t, uploadDocVersionJSON(f.admin, d3.ID, d3.Revision+4, gedPDFv2, "blocked.pdf"), "file")
}

func reopenSignedAndUploadV4(t *testing.T, f gedFixture, docID, rev int64) {
	t.Helper()

	reopenPath := fmt.Sprintf("%s/%d/reabrir", vaultDocsPath, docID)
	tests.AssertValidation422(t, tests.JSON(f.secondAdmin.Client()).PostJSON(reopenPath, map[string]any{"expected_revision": rev, "reason": "Aditivo necessário"}), "signed_justification")
	f.secondAdmin.Client().WithoutRedirects().PostJSON(reopenPath, map[string]any{
		"expected_revision": rev, "reason": "Aditivo necessário", "signed_justification": "Partes concordaram em substituir minuta",
	}).AssertFound()
	reopened := reloadVaultDoc(t, f.firm, docID)
	if reopened.LifecycleState != models.StateRascunho {
		t.Fatalf("expected rascunho, got %s", reopened.LifecycleState)
	}
	uploadDocVersion(f.admin, docID, reopened.Revision, "", gedPDFv2, "v4.pdf").AssertFound()
}

func TestCrossFirm404AndPermission403Guards(t *testing.T) {
	t.Parallel()

	f := newGedFixture(t)
	doc := mustStoreGedDoc(t, f.firm, f.admin, "Doc Restrito", "other", gedPDFv1)
	acting := tests.JSON(f.foreignAdmin.Client())
	tests.AssertNotFound(t,
		acting.PostJSON(fmt.Sprintf("%s/%d/ciclo", vaultDocsPath, doc.ID), map[string]any{"to_state": models.StateRetencao, "expected_revision": doc.Revision}),
		acting.PostJSON(fmt.Sprintf("%s/99999999/ciclo", vaultDocsPath), map[string]any{"to_state": models.StateRetencao, "expected_revision": doc.Revision}),
	)
	tests.AssertForbidden(t, postCycleJSON(f.staff, doc.ID, map[string]any{"to_state": models.StateRetencao, "expected_revision": doc.Revision}))
	tests.AssertForbidden(t, tests.JSON(f.staff.Client()).Get(disposalPath))
}
