package feature_test

import (
	"fmt"
	"net/url"
	"strconv"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

const disposalPath = "/adm/eliminacao-documentos"

var (
	gedPDFv1 = []byte("%PDF-1.7\nGED version 1\n%%EOF")
	gedPDFv2 = []byte("%PDF-1.7\nGED version 2 updated\n%%EOF")
)

type gedFixture struct {
	firm         *tests.Firm
	foreign      *tests.Firm
	admin        *tests.Member
	secondAdmin  *tests.Member
	staff        *tests.Member
	foreignAdmin *tests.Member
}

func newGedFixture(t *testing.T) gedFixture {
	t.Helper()

	firm, foreign := tests.TwoFirms(t, withVaultDisks())

	return gedFixture{
		firm: firm, foreign: foreign,
		admin: firm.Admin(), secondAdmin: firm.Admin(),
		staff: firm.Staff(), foreignAdmin: foreign.Admin(),
	}
}

func setDocLifecycle(t *testing.T, firm *tests.Firm, docID int64, state string, requiresReview bool) {
	t.Helper()

	_, err := db.Exec(firm.Client.Context(),
		"UPDATE vault_documents SET lifecycle_state = ?, requires_review = ? WHERE firm_id = ? AND id = ?",
		state, requiresReview, firm.Model.ID, docID)
	if err != nil {
		t.Fatal(err)
	}
}

func reloadVaultDoc(t *testing.T, firm *tests.Firm, docID int64) models.VaultDocument {
	t.Helper()

	doc, err := model.Find[models.VaultDocument](firm.Client.Context(), docID)
	if err != nil {
		t.Fatal(err)
	}

	return doc
}

func postCycleJSON(member *tests.Member, docID int64, payload map[string]any) *webtest.Response {
	return tests.JSON(member.Client()).PostJSON(fmt.Sprintf("%s/%d/ciclo", vaultDocsPath, docID), payload)
}

func postCycleRedirect(member *tests.Member, docID int64, payload map[string]any) *webtest.Response {
	return member.Client().WithoutRedirects().PostJSON(fmt.Sprintf("%s/%d/ciclo", vaultDocsPath, docID), payload)
}

func uploadDocVersion(member *tests.Member, docID, revision int64, note string, data []byte, name string) *webtest.Response {
	form := url.Values{"expected_revision": {strconv.FormatInt(revision, 10)}}
	if note != "" {
		form.Set("change_note", note)
	}

	return member.Client().WithoutRedirects().Upload(fmt.Sprintf("%s/%d/versoes", vaultDocsPath, docID), form, pdfUpload(name, data))
}

func uploadDocVersionJSON(member *tests.Member, docID, revision int64, data []byte, name string) *webtest.Response {
	form := url.Values{"expected_revision": {strconv.FormatInt(revision, 10)}}

	return tests.JSON(member.Client()).Upload(fmt.Sprintf("%s/%d/versoes", vaultDocsPath, docID), form, pdfUpload(name, data))
}

func docVersions(t *testing.T, firm *tests.Firm, docID int64) []models.VaultDocumentVersion {
	t.Helper()

	rows, err := model.Query[models.VaultDocumentVersion]().
		WhereEq("firm_id", firm.Model.ID).WhereEq("document_id", docID).
		OrderBy("version_number").Get(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return rows
}

func latestDisposalReqID(t *testing.T, firm *tests.Firm) int64 {
	t.Helper()

	id, err := db.SelectOne[int64](firm.Client.Context(),
		"SELECT id FROM vault_disposal_requests WHERE firm_id = ? ORDER BY id DESC LIMIT 1", firm.Model.ID)
	if err != nil {
		t.Fatal(err)
	}

	return id
}

func mustStoreGedDoc(t *testing.T, firm *tests.Firm, actor *tests.Member, title, kind string, data []byte) models.VaultDocument {
	t.Helper()

	return firm.VaultDocument(title, actor, data, func(in *vault.NewDocument) {
		in.Kind = kind
		in.RecordUpload = true
	})
}
