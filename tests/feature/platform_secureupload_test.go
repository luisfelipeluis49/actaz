package feature_test

import (
	"testing"

	"go.laravel.com/cookie"
	"go.laravel.com/crypt"
	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/tests"
)

// xsrfUpload uploads to the Vault with only an encrypted X-XSRF-TOKEN header.
func xsrfUpload(admin *laraveltest.Client, header, title string) *webtest.Response {
	return admin.WithoutRedirects().WithHeader("Sec-Fetch-Site", "").WithHeader("X-XSRF-TOKEN", header).
		Upload(vaultDocsPath, uploadForm(title, "other"), pdfUpload("prova.pdf", samplePDF))
}

func TestXsrfHeaderDecryptsOnlyWithItsCookieNameBinding(t *testing.T) {
	t.Parallel()

	admin := tests.NewFirm(t, withVaultDisks()).Admin().Client()
	token := admin.Get(vaultDocsPath).AssertOK().Request.Session().Token()
	encrypter, err := crypt.From(admin.Context())
	if err != nil {
		t.Fatal(err)
	}

	xsrfUpload(admin, cookie.Encrypt(encrypter, "XSRF-TOKEN", token), "Documento XSRF").AssertFound()
	xsrfUpload(admin, cookie.Encrypt(encrypter, "other", token), "Documento outro").
		AssertForbidden().AssertHeader("X-CSRF-Error", "token-mismatch")
}
