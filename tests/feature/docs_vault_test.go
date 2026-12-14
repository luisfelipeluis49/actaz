package feature_test

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"net/http"
	"net/url"
	"slices"
	"strconv"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/storage"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestSecureUploadCSRFRejectsBeforeFrameworkTempStaging(t *testing.T) {
	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin()
	before := stagedLaravelUploads(t)

	admin.Client().WithHeader("Sec-Fetch-Site", "cross-site").
		Upload(vaultDocsPath, uploadForm("Documento", "other"), pdfUpload("prova.pdf", samplePDF)).
		AssertStatus(http.StatusForbidden).AssertHeader("X-CSRF-Error", "token-mismatch")
	if got := stagedLaravelUploads(t); !slices.Equal(got, before) {
		t.Fatalf("staged temp files changed: %v != %v", got, before)
	}
}

func TestSecureUploadAcceptsAHeaderTokenWithoutAValidFetchSite(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin().Client()
	token := admin.Get(vaultDocsPath).AssertOK().Request.Session().Token()

	admin.WithoutRedirects().WithHeader("Sec-Fetch-Site", "").WithHeader("X-CSRF-TOKEN", token).
		Upload(vaultDocsPath, uploadForm("Documento protegido", "other"), pdfUpload("prova.pdf", samplePDF)).
		AssertFound()
}

func TestUploadsEncryptFilesAndLogAccessWithoutLeakingPlaintext(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin()
	contact := firm.Contact(func(c *models.Contact) { c.ContactType = models.ContactClient; c.Name = "Cliente do Cofre" })
	legalCase := firm.Case(func(c *models.LegalCase) { c.ContactID = &contact.ID; c.Title = "Caso vinculado" })

	uploadContractDocument(t, firm, admin, legalCase.ID, contact.ID)
	doc := latestFirmDoc(t, firm)
	assertEncryptedStorage(t, firm, &doc, legalCase.ID, contact.ID)
	assertListingDownloadAndDelete(t, firm, admin, &doc)
}

func uploadContractDocument(t *testing.T, firm *tests.Firm, admin *tests.Member, caseID, contactID int64) {
	t.Helper()

	extra := url.Values{"legal_case_id": {strconv.FormatInt(caseID, 10)}, "contact_id": {strconv.FormatInt(contactID, 10)}}
	admin.Client().WithoutRedirects().
		Upload(vaultDocsPath, uploadForm("Contrato reservado", "contract", extra), pdfUpload("nome-cliente.pdf", samplePDF)).
		AssertFound()
}

func latestFirmDoc(t *testing.T, firm *tests.Firm) models.VaultDocument {
	t.Helper()

	doc, err := model.Query[models.VaultDocument]().WhereEq("firm_id", firm.Model.ID).OrderByDesc("id").First(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return doc
}

func assertEncryptedStorage(t *testing.T, firm *tests.Firm, doc *models.VaultDocument, caseID, contactID int64) {
	t.Helper()

	ctx := firm.Client.Context()
	wantSum := sha256.Sum256(samplePDF)
	if doc.Kind != "contract" || *doc.LegalCaseID != caseID || *doc.ContactID != contactID ||
		doc.SizeBytes != int64(len(samplePDF)) || doc.Sha256 != hex.EncodeToString(wantSum[:]) {
		t.Fatalf("unexpected doc metadata: %+v", doc)
	}
	if doc.TitleEncrypted == "Contrato reservado" || strings.Contains(doc.StoragePath, "nome-cliente") {
		t.Fatal("title or filename leaked")
	}
	assertCiphertextOnDisk(t, firm, doc)
	if got, err := vault.Title(ctx, doc); err != nil || got != "Contrato reservado" {
		t.Fatalf("Title = %q (%v)", got, err)
	}
}

func assertCiphertextOnDisk(t *testing.T, firm *tests.Firm, doc *models.VaultDocument) {
	t.Helper()

	ctx := firm.Client.Context()
	ciphertext, err := storage.Use(vault.DiskName).Get(ctx, doc.StoragePath)
	if err != nil || bytes.Equal(ciphertext, samplePDF) || bytes.Contains(ciphertext, []byte("private vault document")) {
		t.Fatalf("ciphertext leaked plaintext or failed read: %v", err)
	}
	if plain, err := vault.Contents(ctx, doc); err != nil || !bytes.Equal(plain, samplePDF) {
		t.Fatalf("Contents mismatch: %v", err)
	}
}

func assertListingDownloadAndDelete(t *testing.T, firm *tests.Firm, admin *tests.Member, doc *models.VaultDocument) {
	t.Helper()

	listing := admin.Client().Get(vaultDocsPath).AssertOK().AssertHeader("Cache-Control", "private, no-store")
	tests.AssertInertia(t, listing, "Erp/Law/Vault", nil)
	if !strings.Contains(listing.Body, `"encryptHistory":true`) {
		t.Fatal("Vault listing must encrypt Inertia history")
	}
	tests.AssertEmptyArrayNotNull(t, listing, "documents", "cases", "contacts")
	assertDocArrayFields(t, listing)
	downloadPath := fmt.Sprintf("%s/arquivos/%d", vaultDocsPath, doc.ID)
	admin.Client().Get(downloadPath).AssertOK().
		AssertHeader("Cache-Control", "private, no-store").AssertHeader("X-Content-Type-Options", "nosniff")
	if got := vaultAccessActions(t, firm, doc.ID); !slices.Equal(got, []string{"upload", "view", "download"}) {
		t.Fatalf("access log actions = %v", got)
	}
	assertAccessLogAppendOnly(t, firm, doc.ID)
	assertSoftDeleteKeepsObjectAndHidesDownload(t, firm, admin, doc, downloadPath)
}

func assertDocArrayFields(t *testing.T, listing *webtest.Response) {
	t.Helper()

	docRow := listing.Prop[[]map[string]any]("documents")[0]
	for _, key := range []string{"versions", "lifecycle_logs", "allowed_transitions"} {
		if _, ok := docRow[key].([]any); !ok {
			t.Fatalf("documents.0.%s = %T (%v), want non-null array", key, docRow[key], docRow[key])
		}
	}
}

func assertAccessLogAppendOnly(t *testing.T, firm *tests.Firm, docID int64) {
	t.Helper()

	txErr := db.Transaction(firm.Client.Context(), func(ctx context.Context) error {
		logID, e := db.SelectOne[int64](ctx, "SELECT id FROM vault_access_logs WHERE firm_id = ? AND document_id = ? LIMIT 1", firm.Model.ID, docID)
		if e != nil {
			return e
		}
		_, e = db.Exec(ctx, "UPDATE vault_access_logs SET action = 'delete' WHERE id = ?", logID)
		return e
	})
	if txErr == nil {
		t.Fatal("vault_access_logs UPDATE must fail append-only trigger")
	}
}

func assertSoftDeleteKeepsObjectAndHidesDownload(t *testing.T, firm *tests.Firm, admin *tests.Member, doc *models.VaultDocument, downloadPath string) {
	t.Helper()

	admin.Client().WithoutRedirects().Delete(fmt.Sprintf("%s/%d", vaultDocsPath, doc.ID)).AssertFound()
	deleted, err := model.Find[models.VaultDocument](firm.Client.Context(), doc.ID)
	if err != nil || deleted.DeletedAt == nil {
		t.Fatalf("expected soft delete: %v", err)
	}
	firm.Client.Disk(vault.DiskName).AssertExists(doc.StoragePath)
	admin.Client().Get(downloadPath).AssertNotFound()
}

func TestSealedCaseViewsAreLoggedOnceForListingAndSuccessfulDownloadOnly(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin()
	sealed := firm.SealedCase(admin)
	doc := firm.VaultDocument("Documento do processo sigiloso", admin, samplePDF, func(in *vault.NewDocument) {
		in.Kind, in.LegalCaseID, in.RecordUpload = "evidence", &sealed.ID, true
	})

	admin.Client().Get(vaultDocsPath).AssertOK()
	assertSealedViews(t, firm, sealed.ID, 1)
	admin.Client().Get(fmt.Sprintf("%s/arquivos/%d", vaultDocsPath, doc.ID)).AssertOK()
	assertSealedViews(t, firm, sealed.ID, 2)
	admin.Client().WithoutRedirects().Delete(fmt.Sprintf("%s/%d", vaultDocsPath, doc.ID)).AssertFound()
	assertSealedViews(t, firm, sealed.ID, 2)
}

func assertSealedViews(t *testing.T, firm *tests.Firm, caseID int64, want int) {
	t.Helper()

	if got := sealedViewCount(t, firm, caseID); got != want {
		t.Fatalf("sealed views = %d, want %d", got, want)
	}
}

func TestStrictlyHiddenCaseDocumentsAreFilteredBeforeLimitAndDirectActionsAre404(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withVaultDisks())
	admin, staff := firm.Admin(), firm.Staff()
	doc := seedStrictHiddenVaultFixture(t, firm, admin)

	list := staff.Client().Get(vaultDocsPath).AssertOK()
	tests.AssertInertia(t, list, "Erp/Law/Vault", nil)
	tests.AssertNoLeak(t, list, "Processo restrito", "Título sigiloso da cliente")
	assertHundredVisibleRowsWithoutHidden(t, list, doc.ID)
	if actions := vaultAccessActions(t, firm, doc.ID); slices.Contains(actions, "view") {
		t.Fatalf("hidden doc logged view: %v", actions)
	}
	staff.Client().Get(fmt.Sprintf("%s/arquivos/%d", vaultDocsPath, doc.ID)).AssertNotFound()
	staff.Client().Delete(fmt.Sprintf("%s/%d", vaultDocsPath, doc.ID)).AssertNotFound()
	tests.JSON(staff.Client()).PatchJSON(fmt.Sprintf("%s/%d/confidencialidade", vaultDocsPath, doc.ID), map[string]any{"confidentiality_level": models.LevelNormal}).AssertNotFound()
}

func seedStrictHiddenVaultFixture(t *testing.T, firm *tests.Firm, admin *tests.Member) models.VaultDocument {
	t.Helper()

	sealed := firm.SealedCase(admin, func(c *models.LegalCase) { c.Title = "Título sigiloso da cliente" })
	for i := range 100 {
		firm.VaultDocument(fmt.Sprintf("Documento visível %d", i), admin, samplePDF)
	}

	return firm.VaultDocument("Título sigiloso da cliente", admin, samplePDF, func(in *vault.NewDocument) {
		in.Kind, in.LegalCaseID, in.RecordUpload = "evidence", &sealed.ID, true
	})
}

func assertHundredVisibleRowsWithoutHidden(t *testing.T, list *webtest.Response, hiddenID int64) {
	t.Helper()

	rows := list.Prop[[]map[string]any]("documents")
	if len(rows) != 100 {
		t.Fatalf("visible docs = %d, want 100", len(rows))
	}
	for _, row := range rows {
		if id, ok := row["id"].(float64); ok && int64(id) == hiddenID {
			t.Fatalf("hidden doc %d leaked in listing", hiddenID)
		}
	}
}

func TestOtherFirmsDocumentsAndManageOnlyActionsAreHidden(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t, withVaultDisks())
	foreign := other.VaultDocument("Documento de outro escritório", other.Admin(), samplePDF, func(in *vault.NewDocument) {
		in.RecordUpload = true
	})
	acting := tests.JSON(home.Admin().Client())
	tests.AssertNotFound(t,
		acting.Get(fmt.Sprintf("%s/arquivos/%d", vaultDocsPath, foreign.ID)),
		acting.Get(fmt.Sprintf("%s/arquivos/99999999", vaultDocsPath)),
	)
	own := home.VaultDocument("Documento interno", home.Admin(), samplePDF, func(in *vault.NewDocument) {
		in.RecordUpload = true
	})
	tests.AssertForbidden(t, home.Staff().Client().Delete(fmt.Sprintf("%s/%d", vaultDocsPath, own.ID)))
}

func TestUploadSniffsContentAndEnforcesTheTenMegabyteLimit(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin()
	in := vault.NewDocument{Title: "Arquivo inválido", Kind: "other", UploadedByID: &admin.User.ID}
	if _, err := vault.StoreBytes(firm.Client.Context(), firm.Model.ID, in, []byte("not a PDF")); err == nil {
		t.Fatal("non-PDF bytes must be rejected")
	}
	oversized := append(append([]byte{}, []byte("%PDF-1.7\n")...), make([]byte, vault.MaxDocumentBytes)...)
	in.Title = "Arquivo grande"
	if _, err := vault.StoreBytes(firm.Client.Context(), firm.Model.ID, in, oversized); err == nil {
		t.Fatal("oversized bytes must be rejected")
	}
}

func TestMaximumSizeDocumentUsesACompactBinaryCiphertextAndRoundTrips(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin()
	payload := bytes.Repeat([]byte{'x'}, vault.MaxDocumentBytes)
	copy(payload[:5], "%PDF-")
	doc := firm.VaultDocument("Máximo válido", admin, payload)

	ciphertext, err := storage.Use(vault.DiskName).GetWithLimit(firm.Client.Context(), doc.StoragePath, 12*1024*1024)
	if err != nil || !bytes.HasPrefix(ciphertext, []byte("ACTAZVLT\x01")) || len(ciphertext) >= len(payload)+1024 {
		t.Fatalf("unexpected ciphertext envelope len=%d err=%v", len(ciphertext), err)
	}
	if plain, err := vault.Contents(firm.Client.Context(), &doc); err != nil || !bytes.Equal(plain, payload) {
		t.Fatalf("round trip failed: %v", err)
	}
}

func TestEncryptedFieldsCannotBeSubstitutedBetweenFirmsOrDocuments(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t, withVaultDisks())
	admin := home.Admin()
	first := home.VaultDocument("Documento original", admin, samplePDF)
	second := home.VaultDocument("Documento distinto", admin, samplePDF)

	assertSameFirmAADRejects(t, home.Client.Context(), first, second)
	assertCrossFirmAADRejects(t, home.Client.Context(), first, other.Model.ID)
}

func assertSameFirmAADRejects(t *testing.T, ctx context.Context, first, second models.VaultDocument) {
	t.Helper()

	swapped := second
	swapped.TitleEncrypted, swapped.DataKeyEncrypted = first.TitleEncrypted, first.DataKeyEncrypted
	swapped.StoragePath, swapped.Sha256 = first.StoragePath, first.Sha256
	swapped.SizeBytes, swapped.MimeType = first.SizeBytes, first.MimeType
	assertTitleAndContentFail(t, ctx, &swapped, "same-firm")
}

func assertCrossFirmAADRejects(t *testing.T, ctx context.Context, first models.VaultDocument, otherFirmID int64) {
	t.Helper()

	swapped := first
	swapped.FirmID = otherFirmID
	assertTitleAndContentFail(t, ctx, &swapped, "cross-firm")
}

func assertTitleAndContentFail(t *testing.T, ctx context.Context, doc *models.VaultDocument, label string) {
	t.Helper()

	if _, err := vault.Title(ctx, doc); err == nil {
		t.Fatalf("%s title swap must fail AAD", label)
	}
	if _, err := vault.Contents(ctx, doc); err == nil {
		t.Fatalf("%s content swap must fail AAD", label)
	}
}

func TestDownloadMapsMultimodalMimeExtensionsAndOversizedBodyReturns413(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin()
	assertMultimodalDownloads(t, firm, admin)
	tooLarge := append(append([]byte{}, samplePDF...), bytes.Repeat([]byte{' '}, 11*1024*1024+64*1024)...)
	admin.Client().Upload(vaultDocsPath, uploadForm("Gigante", "other"), pdfUpload("gigante.pdf", tooLarge)).
		AssertStatus(http.StatusRequestEntityTooLarge)
}

type multimodalCase struct {
	bytes    []byte
	declared string
	ext      string
}

func multimodalCases() []multimodalCase {
	return []multimodalCase{
		{[]byte("RIFF\x24\x00\x00\x00WEBPVP8 "), "image/webp", ".webp"},
		{[]byte("ID3\x03\x00\x00\x00\x00\x00\x00"), "audio/mpeg", ".mp3"},
		{[]byte("OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00"), "audio/ogg", ".ogg"},
		{[]byte("\x00\x00\x00\x18ftypM4A \x00\x00\x00\x00M4A "), "audio/m4a", ".m4a"},
		{[]byte("\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42"), "video/mp4", ".mp4"},
		{[]byte("\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01webm"), "video/webm", ".webm"},
	}
}

func assertMultimodalDownloads(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()

	for _, tc := range multimodalCases() {
		in := vault.NewDocument{Title: "Anexo multimodal", Kind: "other", UploadedByID: &admin.User.ID, RecordUpload: true}
		doc, err := vault.StoreAttachmentBytes(firm.Client.Context(), firm.Model.ID, in, tc.bytes, tc.declared)
		if err != nil {
			t.Fatalf("StoreAttachmentBytes(%s): %v", tc.declared, err)
		}
		res := admin.Client().Get(fmt.Sprintf("%s/arquivos/%d", vaultDocsPath, doc.ID)).AssertOK()
		if disp := res.Header.Get("Content-Disposition"); !strings.Contains(disp, tc.ext) {
			t.Fatalf("expected %s in Content-Disposition %q", tc.ext, disp)
		}
	}
}

func TestTheVaultRoutesObeyTheSecurityMatrix(t *testing.T) {
	diskOpt := []laraveltest.Option{withVaultDisks()}
	tests.RunSecurityMatrix(t, []tests.Endpoint{
		{Name: "vault index", Method: tests.MethodGet, Path: vaultDocsPath, Permission: policies.PermissionVaultView, With: diskOpt},
		{Name: "vault download", Method: tests.MethodGet, Path: vaultDocsPath + "/arquivos/{id}", Permission: policies.PermissionVaultView, Create: createMatrixDoc, With: diskOpt},
		{Name: "vault confidentiality", Method: tests.MethodPatch, Path: vaultDocsPath + "/{id}/confidencialidade", Permission: policies.PermissionVaultManage, Create: createMatrixConfidentiality, With: diskOpt},
		{Name: "vault delete", Method: tests.MethodDelete, Path: vaultDocsPath + "/{id}", Permission: policies.PermissionVaultManage, Create: createMatrixDoc, With: diskOpt},
	})
}

func createMatrixDoc(_ testing.TB, firm *tests.Firm) tests.Target {
	doc := firm.VaultDocument("Matriz", firm.Admin(), samplePDF)

	return tests.Target{ID: doc.ID}
}

func createMatrixConfidentiality(t testing.TB, firm *tests.Firm) tests.Target {
	target := createMatrixDoc(t, firm)
	target.Body = map[string]any{"confidentiality_level": models.LevelConfidential}

	return target
}

func TestConfidentialityDowngradeRequiresReasonAndLogsActivity(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withVaultDisks())
	admin, staff := firm.Admin(), firm.Staff()
	doc := firm.VaultDocument("Documento com sigilo ajustável", admin, samplePDF)
	patchPath := fmt.Sprintf("%s/%d/confidencialidade", vaultDocsPath, doc.ID)

	tests.JSON(staff.Client()).PatchJSON(patchPath, map[string]any{"confidentiality_level": models.LevelConfidential}).AssertForbidden()
	tests.JSON(admin.Client()).PatchJSON(patchPath, map[string]any{"confidentiality_level": models.LevelConfidential}).AssertRedirect(vaultDocsPath)
	noReason := tests.JSON(admin.Client()).PatchJSON(patchPath, map[string]any{"confidentiality_level": models.LevelNormal})
	tests.AssertValidation422(t, noReason, "reason")
	tests.JSON(admin.Client()).PatchJSON(patchPath, map[string]any{"confidentiality_level": models.LevelNormal, "reason": "Levantamento autorizado"}).AssertRedirect(vaultDocsPath)
	assertConfidentialityActivityLogged(t, firm, doc.ID)
}

func assertConfidentialityActivityLogged(t *testing.T, firm *tests.Firm, docID int64) {
	t.Helper()

	updated, err := model.Find[models.VaultDocument](firm.Client.Context(), docID)
	if err != nil || updated.ConfidentialityLevel != models.LevelNormal {
		t.Fatalf("level = %q (%v), want normal", updated.ConfidentialityLevel, err)
	}
	count, err := db.Table("activity_log").Where("firm_id", "=", firm.Model.ID).
		Where("action", "=", "vault_document.confidentiality_changed").Where("subject_id", "=", docID).Count(firm.Client.Context())
	if err != nil || count != 2 {
		t.Fatalf("activity_logs count = %d (%v), want 2", count, err)
	}
}
