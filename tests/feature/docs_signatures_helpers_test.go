package feature_test

import (
	"context"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/signing"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

var (
	sigSamplePDF = []byte("%PDF-1.7\nSignature source document\n%%EOF")
	sigSignedPDF = []byte("%PDF-1.7\nSigned by the provider\n%%EOF")
)

const sigAppURL = "https://app.example.test"

func newSignatureFirm(t *testing.T) (*tests.Firm, *tests.Member, *signing.FakeSigner) {
	t.Helper()
	firm := tests.NewFirm(t, laraveltest.FakeDisk(vault.DiskName))
	fake := signing.NewFakeSigner()
	services.From(firm.Client.Context()).Signer = fake

	return firm, firm.Admin(), fake
}

func approvedSignaturePDF(t *testing.T, firm *tests.Firm, admin *tests.Member, title string, raw []byte) models.VaultDocument {
	t.Helper()
	ctx := firm.Client.Context()
	doc, err := vault.StoreBytes(ctx, firm.Model.ID, vault.NewDocument{
		Title: title, Kind: "contract", UploadedByID: &admin.User.ID, RecordUpload: true,
	}, raw)
	if err != nil {
		t.Fatalf("StoreBytes: %v", err)
	}
	if _, err := db.Exec(ctx, "UPDATE vault_documents SET lifecycle_state = 'aprovado' WHERE firm_id = ? AND id = ?",
		firm.Model.ID, doc.ID); err != nil {
		t.Fatalf("approve doc: %v", err)
	}
	loaded, err := model.Query[models.VaultDocument]().WhereEq("id", doc.ID).First(ctx)
	if err != nil {
		t.Fatalf("reload doc: %v", err)
	}

	return loaded
}

func defaultSigners() []signing.NewSigner {
	return []signing.NewSigner{{Name: "Maria Silva", Email: "maria.silva@example.com.br"}}
}

func loadSignatureRequest(t *testing.T, ctx context.Context, id int64) models.SignatureRequest {
	t.Helper()
	req, err := model.Query[models.SignatureRequest]().WhereEq("id", id).First(ctx)
	if err != nil {
		t.Fatalf("load SignatureRequest %d: %v", id, err)
	}

	return req
}

func sendPendingSignature(t *testing.T, firm *tests.Firm, admin *tests.Member, doc models.VaultDocument, fake *signing.FakeSigner) int64 {
	t.Helper()
	ctx := firm.Client.Context()
	id, err := signing.Create(ctx, firm.Model.ID, admin.User.ID, doc.ID, defaultSigners())
	if err != nil {
		t.Fatalf("signing.Create: %v", err)
	}
	req := loadSignatureRequest(t, ctx, id)
	if err := signing.Send(ctx, firm.Model.ID, admin.User.ID, id, req.Revision, doc.Sha256, fake, sigAppURL); err != nil {
		t.Fatalf("signing.Send: %v", err)
	}

	return id
}

func secretFromCallbackURL(t *testing.T, callbackURL string) string {
	t.Helper()
	_, secret, ok := strings.Cut(callbackURL, "secret=")
	if !ok || secret == "" {
		t.Fatalf("expected secret= in callback URL %q", callbackURL)
	}

	return secret
}

func providerRefOf(t *testing.T, ctx context.Context, id int64) string {
	t.Helper()
	ref, err := db.SelectOne[string](ctx, "SELECT provider_ref FROM signature_requests WHERE id = ?", id)
	if err != nil {
		t.Fatalf("provider_ref: %v", err)
	}

	return ref
}
