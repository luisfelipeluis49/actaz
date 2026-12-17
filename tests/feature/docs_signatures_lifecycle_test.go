package feature_test

import (
	"context"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/signing"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestADocumentChangedWhileSigningFailsTheRequestAndAttachesNothing(t *testing.T) {
	t.Parallel()
	firm, admin, fake := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato alterado", sigSamplePDF)
	id := sendPendingSignature(t, firm, admin, doc, fake)

	_, _ = db.Exec(ctx, "UPDATE vault_documents SET lifecycle_state = 'rascunho' WHERE id = ?", doc.ID)
	fake.SetState(signing.ProviderState{Status: signing.ProviderSigned, SignedPDF: sigSignedPDF})

	status, err := signing.Consult(ctx, firm.Model.ID, id, fake)
	if err != nil || status != "failed" {
		t.Fatalf("expected failed status, got %q, err=%v", status, err)
	}
	after, _ := model.Query[models.VaultDocument]().WhereEq("id", doc.ID).First(ctx)
	if after.CurrentVersionNumber != 1 || after.LifecycleState != "rascunho" {
		t.Fatalf("expected unchanged rascunho v1, got %s v%d", after.LifecycleState, after.CurrentVersionNumber)
	}
}

func TestCancelChecksTheRevisionAndACancelledRequestCannotBeCancelledAgain(t *testing.T) {
	t.Parallel()
	firm, admin, _ := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato a cancelar", sigSamplePDF)
	id, err := signing.Create(ctx, firm.Model.ID, admin.User.ID, doc.ID, defaultSigners())
	if err != nil {
		t.Fatalf("Create: %v", err)
	}
	rev := loadSignatureRequest(t, ctx, id).Revision
	if err := signing.Cancel(ctx, firm.Model.ID, admin.User.ID, id, rev+1); err == nil {
		t.Fatal("expected stale cancel error")
	}
	if err := signing.Cancel(ctx, firm.Model.ID, admin.User.ID, id, rev); err != nil || loadSignatureRequest(t, ctx, id).Status != "cancelled" {
		t.Fatalf("expected cancelled status, err=%v", err)
	}
	if err := signing.Cancel(ctx, firm.Model.ID, admin.User.ID, id, rev+1); err == nil {
		t.Fatal("expected terminal cancel error")
	}
}

func TestErasureMergeExportAndMemberRemovalCoverTheSignatureRecords(t *testing.T) {
	t.Parallel()
	firm, admin, _ := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato com signatário", sigSamplePDF)
	contactID := createTestContact(t, ctx, firm.Model.ID, "Maria Signatária", nil)
	id, err := signing.Create(ctx, firm.Model.ID, admin.User.ID, doc.ID, []signing.NewSigner{
		{Name: "Maria Signatária", Email: "maria.signataria@example.com.br", ContactID: &contactID},
	})
	if err != nil {
		t.Fatalf("Create: %v", err)
	}
	assertSignatureExportScrubAndPseudonym(t, ctx, firm.Model.ID, admin.User.ID, contactID, id)
}

func assertSignatureExportScrubAndPseudonym(t *testing.T, ctx context.Context, firmID, adminID, contactID, reqID int64) {
	t.Helper()
	exported, err := signing.ExportForContact(ctx, firmID, contactID)
	if err != nil || len(exported) != 1 || exported[0].SignerStatus != "pending" {
		t.Fatalf("unexpected export: %+v, err=%v", exported, err)
	}
	if err := db.Transaction(ctx, func(ctx context.Context) error { return signing.ScrubContactIn(ctx, firmID, contactID) }); err != nil {
		t.Fatalf("ScrubContactIn: %v", err)
	}
	views, err := signing.SignerViews(ctx, firmID, reqID)
	if err != nil || views[0].Name != "[removido]" || views[0].Email != "[removido]" {
		t.Fatalf("expected scrubbed signer views, got %+v, err=%v", views, err)
	}
	assertMemberPseudonymizedInTrail(t, ctx, firmID, adminID, reqID)
}

func assertMemberPseudonymizedInTrail(t *testing.T, ctx context.Context, firmID, adminID, reqID int64) {
	t.Helper()
	if err := db.Transaction(ctx, func(ctx context.Context) error {
		if _, err := db.Exec(ctx, "SELECT set_config('actaz.erasure', 'on', true)"); err != nil {
			return err
		}
		return signing.PseudonymizeMemberIn(ctx, firmID, adminID, "membro-removido")
	}); err != nil {
		t.Fatalf("PseudonymizeMemberIn: %v", err)
	}
	actors, _ := db.SelectOne[int64](ctx, `SELECT count(*) FROM signature_events
		WHERE request_id = ? AND actor_user_id IS NULL AND actor_pseudonym = 'membro-removido'`, reqID)
	if actors < 1 {
		t.Fatalf("expected pseudonymized event, got %d", actors)
	}
}

func TestThePageLoadsForManagersAndForReadOnlyMembers(t *testing.T) {
	t.Parallel()
	firm, admin, fake := newSignatureFirm(t)
	doc := approvedSignaturePDF(t, firm, admin, "Contrato visível", sigSamplePDF)
	sendPendingSignature(t, firm, admin, doc, fake)

	admin.Client().Get("/erp/juridico/assinaturas").AssertOK()
	firm.Staff().Client().Get("/erp/juridico/assinaturas").AssertOK()
}

func TestADocumentWithAnOpenRequestIsFrozenUntilTheRequestEnds(t *testing.T) {
	t.Parallel()
	firm, admin, fake := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato congelado", sigSamplePDF)
	id, err := signing.Create(ctx, firm.Model.ID, admin.User.ID, doc.ID, defaultSigners())
	if err != nil {
		t.Fatalf("Create: %v", err)
	}
	assertFrozenWhileOpen(t, ctx, firm, admin, doc)
	assertUnfrozenAfterSigned(t, ctx, firm, admin, doc, id, fake)
}

func assertFrozenWhileOpen(t *testing.T, ctx context.Context, firm *tests.Firm, admin *tests.Member, doc models.VaultDocument) {
	t.Helper()
	frozen := vault.TransitionInput{ToState: "arquivado", ExpectedRevision: doc.Revision}
	if _, err := vault.TransitionDocument(ctx, firm.Model.ID, doc.ID, admin.User.ID, frozen); err == nil {
		t.Fatal("expected transition blocked while pending")
	}
	if _, err := vault.UploadNewVersion(ctx, firm.Model.ID, doc.ID, admin.User.ID, doc.Revision, sigSignedPDF, nil); err == nil {
		t.Fatal("expected upload blocked while pending")
	}
	loaded, _ := model.Query[models.VaultDocument]().WhereEq("id", doc.ID).First(ctx)
	if err := vault.SoftDelete(ctx, admin.User.ID, &loaded); err == nil {
		t.Fatal("expected soft delete blocked while pending")
	}
	if _, err := vault.ReabrirDocument(ctx, firm.Model.ID, doc.ID, admin.User.ID, doc.Revision, "motivo", nil); err == nil {
		t.Fatal("expected reabrir blocked while pending")
	}
}

func assertUnfrozenAfterSigned(t *testing.T, ctx context.Context, firm *tests.Firm, admin *tests.Member, doc models.VaultDocument, id int64, fake *signing.FakeSigner) {
	t.Helper()
	req := loadSignatureRequest(t, ctx, id)
	if err := signing.Send(ctx, firm.Model.ID, admin.User.ID, id, req.Revision, doc.Sha256, fake, sigAppURL); err != nil {
		t.Fatalf("Send: %v", err)
	}
	if _, err := vault.TransitionDocument(ctx, firm.Model.ID, doc.ID, admin.User.ID, vault.TransitionInput{ToState: "arquivado", ExpectedRevision: doc.Revision}); err == nil {
		t.Fatal("expected transition blocked while sent")
	}
	fake.SetState(signing.ProviderState{Status: signing.ProviderSigned, SignedPDF: sigSignedPDF})
	if st, err := signing.Consult(ctx, firm.Model.ID, id, fake); err != nil || st != "signed" {
		t.Fatalf("expected signed, got %q, err=%v", st, err)
	}
	after, _ := model.Query[models.VaultDocument]().WhereEq("id", doc.ID).First(ctx)
	if _, err := vault.UploadNewVersion(ctx, firm.Model.ID, doc.ID, admin.User.ID, after.Revision, sigSamplePDF, nil); err != nil && strings.Contains(err.Error(), "assinatura") {
		t.Fatalf("expected unfrozen after terminal signature, got %v", err)
	}
}

func TestSignersAreLinkedToTheFirmsContactWithTheSameEmail(t *testing.T) {
	t.Parallel()
	firm, admin, _ := newSignatureFirm(t)
	otherFirm := firm.Another()
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato vinculado", sigSamplePDF)
	emailA := "Maria.Silva@Example.com.br"
	emailB := "joao@example.com.br"
	contactID := createTestContact(t, ctx, firm.Model.ID, "Maria Contato", &emailA)
	foreignID := createTestContact(t, ctx, otherFirm.Model.ID, "Outra", &emailB)

	id, err := signing.Create(ctx, firm.Model.ID, admin.User.ID, doc.ID, []signing.NewSigner{
		{Name: "Maria Silva", Email: "maria.silva@example.com.br"},
		{Name: "João", Email: "joao@example.com.br"},
	})
	if err != nil {
		t.Fatalf("Create: %v", err)
	}
	assertLinkedContactsAndForeignRefusal(t, ctx, firm, admin, id, contactID, foreignID)
}

func assertLinkedContactsAndForeignRefusal(t *testing.T, ctx context.Context, firm *tests.Firm, admin *tests.Member, reqID, contactID, foreignID int64) {
	t.Helper()
	type link struct {
		Position  int32
		ContactID *int64
	}
	links, _ := db.Select[link](ctx, "SELECT position, contact_id FROM signature_signers WHERE request_id = ? ORDER BY position", reqID)
	if len(links) != 2 || links[0].ContactID == nil || *links[0].ContactID != contactID || links[1].ContactID != nil {
		t.Fatalf("unexpected linked contacts: %+v", links)
	}
	doc2 := approvedSignaturePDF(t, firm, admin, "Contrato vinculado 2", []byte("%PDF-1.7\nDois\n%%EOF"))
	if _, err := signing.Create(ctx, firm.Model.ID, admin.User.ID, doc2.ID, []signing.NewSigner{
		{Name: "X", Email: "x@example.com.br", ContactID: &foreignID},
	}); err == nil {
		t.Fatal("expected foreign contact_id to be refused")
	}
}

func TestARequestStuckInSendingCanBeCancelledOrSweptOnlyWhenStale(t *testing.T) {
	t.Parallel()
	firm, admin, _ := newSignatureFirm(t)
	ctx := firm.Client.Context()
	doc := approvedSignaturePDF(t, firm, admin, "Contrato preso", sigSamplePDF)
	id, _ := signing.Create(ctx, firm.Model.ID, admin.User.ID, doc.ID, defaultSigners())
	_, _ = db.Exec(ctx, "UPDATE signature_requests SET status = 'sending', updated_at = now() WHERE id = ?", id)
	rev := loadSignatureRequest(t, ctx, id).Revision

	if err := signing.Cancel(ctx, firm.Model.ID, admin.User.ID, id, rev); err == nil {
		t.Fatal("expected fresh sending cancel to fail")
	}
	if n, err := signing.SweepStaleSending(ctx); err != nil || n != 0 {
		t.Fatalf("expected 0 swept while fresh, got %d, err=%v", n, err)
	}
	assertStaleCancelAndSweep(t, ctx, firm.Model.ID, admin.User.ID, doc.ID, id, rev)
}

func assertStaleCancelAndSweep(t *testing.T, ctx context.Context, firmID, adminID, docID, id, rev int64) {
	t.Helper()
	_, _ = db.Exec(ctx, "UPDATE signature_requests SET updated_at = now() - interval '1 hour' WHERE id = ?", id)
	if err := signing.Cancel(ctx, firmID, adminID, id, rev); err != nil || loadSignatureRequest(t, ctx, id).Status != "cancelled" {
		t.Fatalf("expected stale cancel to succeed, err=%v", err)
	}
	id2, _ := signing.Create(ctx, firmID, adminID, docID, defaultSigners())
	_, _ = db.Exec(ctx, "UPDATE signature_requests SET status = 'sending', updated_at = now() - interval '1 hour' WHERE id = ?", id2)
	if n, err := signing.SweepStaleSending(ctx); err != nil || n != 1 || loadSignatureRequest(t, ctx, id2).Status != "failed" {
		t.Fatalf("expected 1 swept to failed, got %d, err=%v", n, err)
	}
	if n, err := signing.SweepStaleSending(ctx); err != nil || n != 0 {
		t.Fatalf("expected idempotent 0, got %d, err=%v", n, err)
	}
}

func createTestContact(t *testing.T, ctx context.Context, firmID int64, name string, email *string) int64 {
	t.Helper()
	id, err := db.SelectOne[int64](ctx, `INSERT INTO contacts
		(firm_id, name, email, contact_type, status, source, created_at, updated_at)
		VALUES (?, ?, ?, 'lead', 'active', 'manual', now(), now()) RETURNING id`,
		firmID, name, email)
	if err != nil {
		t.Fatalf("createTestContact: %v", err)
	}

	return id
}
