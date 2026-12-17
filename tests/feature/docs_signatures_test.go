package feature_test

import (
	"bytes"
	"fmt"
	"net/http"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/signing"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestSendPinsTheReviewedBytesAndStoresOnlyAHashOfTheCallbackSecret(t *testing.T) {
	t.Parallel()
	firm, admin, fake := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato de honorários", sigSamplePDF)

	id := sendPendingSignature(t, firm, admin, doc, fake)
	req := loadSignatureRequest(t, ctx, id)
	if req.Status != "sent" || req.Provider == nil || *req.Provider != "fake" || req.PreSignSHA256 != signing.SHA256Hex(sigSamplePDF) {
		t.Fatalf("unexpected request state: %+v", req)
	}
	assertSentPayloadAndSecretHash(t, firm, id, fake)
}

func assertSentPayloadAndSecretHash(t *testing.T, firm *tests.Firm, id int64, fake *signing.FakeSigner) {
	t.Helper()
	ctx := firm.Client.Context()
	sent := fake.Sent()
	if len(sent) != 1 || !bytes.Equal(sent[0].PDF, sigSamplePDF) || sent[0].SignerCount != 1 || strings.Contains(sent[0].ExternalRef, "Contrato") {
		t.Fatalf("unexpected sent payload: %+v", sent)
	}
	secret := secretFromCallbackURL(t, sent[0].CallbackURL)
	storedHash, err := db.SelectOne[string](ctx, "SELECT callback_token_sha256 FROM signature_requests WHERE id = ?", id)
	if err != nil || storedHash != signing.SHA256Hex([]byte(secret)) {
		t.Fatalf("stored hash mismatch: %q, err=%v", storedHash, err)
	}
	sealedName, err := db.SelectOne[string](ctx, "SELECT name_encrypted FROM signature_signers WHERE request_id = ?", id)
	if err != nil || sealedName == "Maria Silva" {
		t.Fatalf("signer name must be sealed: %q, err=%v", sealedName, err)
	}
}

func TestAWrongDigestOrAStaleRevisionSendsNothing(t *testing.T) {
	t.Parallel()
	firm, admin, fake := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Procuração", sigSamplePDF)
	id, err := signing.Create(ctx, firm.Model.ID, admin.User.ID, doc.ID, defaultSigners())
	if err != nil {
		t.Fatalf("Create: %v", err)
	}
	rev := loadSignatureRequest(t, ctx, id).Revision
	assertSendRejected(t, firm, admin, id, rev, strings.Repeat("0", 64), fake)
	assertSendRejected(t, firm, admin, id, rev+5, doc.Sha256, fake)
	assertSendHTTPGuards(t, admin, id, rev, doc.Sha256, fake)
	if len(fake.Sent()) != 0 || loadSignatureRequest(t, ctx, id).Status != "pending" {
		t.Fatal("expected no outbound send and pending status")
	}
}

func assertSendHTTPGuards(t *testing.T, admin *tests.Member, id, rev int64, sha string, fake *signing.FakeSigner) {
	t.Helper()
	url := fmt.Sprintf("/erp/juridico/assinaturas/%d/envio", id)
	admin.Client().WithoutRedirects().PostJSON(url, map[string]any{
		"revision": fmt.Sprint(rev), "confirmed_sha256": strings.Repeat("0", 64),
	}).AssertUnprocessable()
	admin.Client().WithoutRedirects().PostJSON(url, map[string]any{
		"revision": fmt.Sprint(rev + 5), "confirmed_sha256": sha,
	}).AssertStatus(http.StatusConflict)
	_ = fake
}

func TestSigilosoConfidencialAndSealedCaseDocumentsArePlainNotFound(t *testing.T) {
	t.Parallel()
	firm, admin, _ := newSignatureFirm(t)
	ctx := firm.Client.Context()
	sigiloso := approvedSignaturePDF(t, firm, admin, "Documento sigiloso", sigSamplePDF)
	confidencial := approvedSignaturePDF(t, firm, admin, "Documento confidencial", sigSamplePDF)
	inSealed := approvedSignaturePDF(t, firm, admin, "Documento do processo sigiloso", sigSamplePDF)
	sealedCase := firm.Case(func(c *models.LegalCase) { c.Title = "Processo em segredo de justiça"; c.IsSealed = true })

	_, _ = db.Exec(ctx, "UPDATE vault_documents SET confidentiality_level = 'sigiloso' WHERE id = ?", sigiloso.ID)
	_, _ = db.Exec(ctx, "UPDATE vault_documents SET confidentiality_level = 'confidencial' WHERE id = ?", confidencial.ID)
	_, _ = db.Exec(ctx, "UPDATE vault_documents SET legal_case_id = ? WHERE id = ?", sealedCase.ID, inSealed.ID)

	for _, docID := range []int64{sigiloso.ID, confidencial.ID, inSealed.ID} {
		admin.Client().WithoutRedirects().PostJSON("/erp/juridico/assinaturas", map[string]any{
			"vault_document_id": fmt.Sprint(docID), "signers": "Maria Silva | maria.silva@example.com.br",
		}).AssertNotFound()
	}
}

func TestOnlyApprovedPDFsStartARequestAndMembersWithoutThePermissionAreRefused(t *testing.T) {
	t.Parallel()
	firm, admin, _ := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato arquivado", sigSamplePDF)
	_, _ = db.Exec(ctx, "UPDATE vault_documents SET lifecycle_state = 'arquivado' WHERE id = ?", doc.ID)

	admin.Client().WithoutRedirects().PostJSON("/erp/juridico/assinaturas", map[string]any{
		"vault_document_id": fmt.Sprint(doc.ID), "signers": "Maria Silva | maria.silva@example.com.br",
	}).AssertUnprocessable()

	firm.Staff().Client().WithoutRedirects().PostJSON("/erp/juridico/assinaturas", map[string]any{
		"vault_document_id": fmt.Sprint(doc.ID), "signers": "Maria Silva | maria.silva@example.com.br",
	}).AssertForbidden()
}

func TestAForgedSecretAndAnUnknownReferenceGetTheSameNotFound(t *testing.T) {
	t.Parallel()
	firm, admin, fake := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato", sigSamplePDF)
	id := sendPendingSignature(t, firm, admin, doc, fake)
	token := providerRefOf(t, ctx, id)

	firm.Client.WithoutRedirects().PostJSON("/webhooks/assinaturas/zapsign?secret="+strings.Repeat("f", 64), map[string]any{"token": token}).AssertNotFound()
	firm.Client.WithoutRedirects().PostJSON("/webhooks/assinaturas/zapsign?secret=whatever", map[string]any{"token": "no-such-reference"}).AssertNotFound()
	firm.Client.WithoutRedirects().PostJSON("/webhooks/assinaturas/zapsign", map[string]any{"token": token}).AssertNotFound()

	if got := loadSignatureRequest(t, ctx, id).Status; got != "sent" {
		t.Fatalf("expected status sent, got %s", got)
	}
}

func TestASignedCallbackAttachesANewVersionAndReplaysChangeNothing(t *testing.T) {
	t.Parallel()
	firm, admin, fake := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato assinado", sigSamplePDF)
	id := sendPendingSignature(t, firm, admin, doc, fake)
	secret := secretFromCallbackURL(t, fake.Sent()[0].CallbackURL)
	token := providerRefOf(t, ctx, id)
	fake.SetState(signing.ProviderState{Status: signing.ProviderSigned, SignedPDF: sigSignedPDF})

	firm.Client.WithoutRedirects().PostJSON("/webhooks/assinaturas/zapsign?secret="+secret, map[string]any{"token": token}).AssertOK()
	assertSignedVersionAttached(t, firm, id, doc.ID)
	assertReplayAndTerminalConflict(t, firm, admin, id, doc, secret, token, fake)
}

func assertSignedVersionAttached(t *testing.T, firm *tests.Firm, id, docID int64) {
	t.Helper()
	ctx := firm.Client.Context()
	req := loadSignatureRequest(t, ctx, id)
	if req.Status != "signed" || req.SignedSHA256 == nil || *req.SignedSHA256 != signing.SHA256Hex(sigSignedPDF) {
		t.Fatalf("unexpected signed request: %+v", req)
	}
	after, err := model.Query[models.VaultDocument]().WhereEq("id", docID).First(ctx)
	if err != nil || after.LifecycleState != "assinado" || after.CurrentVersionNumber != 2 || after.Sha256 != signing.SHA256Hex(sigSignedPDF) {
		t.Fatalf("unexpected vault document after sign: %+v, err=%v", after, err)
	}
	gotBytes, err := vault.Contents(ctx, &after)
	if err != nil || !bytes.Equal(gotBytes, sigSignedPDF) {
		t.Fatalf("signed bytes mismatch, err=%v", err)
	}
}

func assertReplayAndTerminalConflict(t *testing.T, firm *tests.Firm, admin *tests.Member, id int64, doc models.VaultDocument, secret, token string, fake *signing.FakeSigner) {
	t.Helper()
	ctx := firm.Client.Context()
	before, _ := db.SelectOne[int64](ctx, "SELECT count(*) FROM signature_events WHERE request_id = ?", id)
	firm.Client.WithoutRedirects().PostJSON("/webhooks/assinaturas/zapsign?secret="+secret, map[string]any{"token": token}).AssertOK()
	after, _ := db.SelectOne[int64](ctx, "SELECT count(*) FROM signature_events WHERE request_id = ?", id)
	if before != after {
		t.Fatalf("replay appended event: before=%d after=%d", before, after)
	}
	rev := loadSignatureRequest(t, ctx, id).Revision
	if err := signing.Cancel(ctx, firm.Model.ID, admin.User.ID, id, rev); err == nil {
		t.Fatal("expected cancel on terminal request to fail")
	}
	if err := signing.Send(ctx, firm.Model.ID, admin.User.ID, id, rev, doc.Sha256, fake, sigAppURL); err == nil {
		t.Fatal("expected send on terminal request to fail")
	}
}

func TestARefusalIsTerminalAndKeepsTheDocumentApproved(t *testing.T) {
	t.Parallel()
	firm, admin, fake := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato recusado", sigSamplePDF)
	id := sendPendingSignature(t, firm, admin, doc, fake)
	fake.SetState(signing.ProviderState{Status: signing.ProviderRefused})

	status, err := signing.Consult(ctx, firm.Model.ID, id, fake)
	if err != nil || status != "refused" || loadSignatureRequest(t, ctx, id).Status != "refused" {
		t.Fatalf("expected refused status, got %q, err=%v", status, err)
	}
	after, _ := model.Query[models.VaultDocument]().WhereEq("id", doc.ID).First(ctx)
	if after.LifecycleState != "aprovado" || after.CurrentVersionNumber != 1 {
		t.Fatalf("expected approved v1, got %s v%d", after.LifecycleState, after.CurrentVersionNumber)
	}
}

func assertSendRejected(t *testing.T, firm *tests.Firm, admin *tests.Member, id, rev int64, digest string, fake *signing.FakeSigner) {
	t.Helper()
	if err := signing.Send(firm.Client.Context(), firm.Model.ID, admin.User.ID, id, rev, digest, fake, sigAppURL); err == nil {
		t.Fatalf("expected rejection for revision %d digest %.8s", rev, digest)
	}
}
