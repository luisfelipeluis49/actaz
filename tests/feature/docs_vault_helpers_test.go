package feature_test

import (
	"net/url"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

const vaultDocsPath = "/erp/juridico/documentos"

var samplePDF = []byte("%PDF-1.7\nprivate vault document\n%%EOF")

func withVaultDisks() laraveltest.Option {
	return laraveltest.FakeDisk(vault.DiskName, vault.FilingProofsDisk)
}

func pdfUpload(name string, content []byte) webtest.File {
	return webtest.File{Field: "file", Name: name, Content: content}
}

func stagedLaravelUploads(t *testing.T) []string {
	t.Helper()

	entries, err := os.ReadDir(os.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	var names []string
	for _, e := range entries {
		if strings.HasPrefix(e.Name(), "laravel-upload-") {
			names = append(names, filepath.Join(os.TempDir(), e.Name()))
		}
	}
	sort.Strings(names)

	return names
}

func vaultAccessActions(t *testing.T, firm *tests.Firm, docID int64) []string {
	t.Helper()

	actions, err := db.Select[string](firm.Client.Context(),
		"SELECT action FROM vault_access_logs WHERE firm_id = ? AND document_id = ? ORDER BY id",
		firm.Model.ID, docID)
	if err != nil {
		t.Fatal(err)
	}

	return actions
}

func sealedViewCount(t *testing.T, firm *tests.Firm, caseID int64) int {
	t.Helper()

	count, err := db.Table("sealed_case_views").
		Where("firm_id", "=", firm.Model.ID).Where("legal_case_id", "=", caseID).Count(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return count
}

func uploadForm(title, kind string, extras ...url.Values) url.Values {
	form := url.Values{"title": {title}, "kind": {kind}}
	for _, extra := range extras {
		for k, vals := range extra {
			form[k] = vals
		}
	}

	return form
}
