package feature_test

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"strings"
	"sync"
	"testing"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestEligibleCaseErasureDestroysVaultKeysAndPreservesIDOnlyAccessLogs(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin()
	legalCase := firm.Case(func(c *models.LegalCase) { c.Title = "Caso de retenção concluída" })
	markCaseClosedIn2020(t, firm.Client.Context(), firm.Model.ID, legalCase.ID)
	doc := firm.VaultDocument("Documento a eliminar", admin, samplePDF, func(in *vault.NewDocument) {
		in.LegalCaseID, in.RecordUpload = &legalCase.ID, true
	})

	erased, err := vault.PurgeCase(firm.Client.Context(), date.Of(tests.Today(firm.Client)), &legalCase)
	if err != nil || erased != 1 {
		t.Fatalf("PurgeCase = %d (%v)", erased, err)
	}
	firm.Client.Disk(vault.DiskName).AssertMissing(doc.StoragePath)
	assertDocErasedAndLogsKept(t, firm, doc.ID)
}

func markCaseClosedIn2020(t *testing.T, ctx context.Context, firmID, caseID int64) {
	t.Helper()

	if _, err := db.Exec(ctx, "UPDATE legal_cases SET status = 'closed', closed_on = '2020-01-01' WHERE firm_id = ? AND id = ?", firmID, caseID); err != nil {
		t.Fatal(err)
	}
}

func assertDocErasedAndLogsKept(t *testing.T, firm *tests.Firm, docID int64) {
	t.Helper()

	erased, err := model.Find[models.VaultDocument](firm.Client.Context(), docID)
	if err != nil {
		t.Fatal(err)
	}
	if erased.ErasedAt == nil || erased.DeletedAt == nil || erased.TitleEncrypted != "" ||
		erased.DataKeyEncrypted != "" || erased.LegalCaseID != nil || erased.ContactID != nil {
		t.Fatalf("unexpected erased doc state: %+v", erased)
	}
	if got := vaultAccessActions(t, firm, docID); len(got) != 1 || got[0] != "upload" {
		t.Fatalf("access logs after erasure = %v, want [upload]", got)
	}
}

func TestFilingProofErasureIsASafeTombstoneAndFinishesPendingSourceCleanup(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin()
	legalCase := firm.Case(func(c *models.LegalCase) { c.Title = "Processo com comprovante eliminado" })
	deadline := firm.Deadline(legalCase.ID, func(d *models.Deadline) { d.Title = "Prazo com comprovante" })
	proof, doc, sourcePath := storeProofWithPendingSource(t, firm, admin, deadline, legalCase)

	markCaseClosedIn2020(t, firm.Client.Context(), firm.Model.ID, legalCase.ID)
	erased, err := vault.PurgeCase(firm.Client.Context(), date.Of(tests.Today(firm.Client)), &legalCase)
	if err != nil || erased != 1 {
		t.Fatalf("PurgeCase = %d (%v)", erased, err)
	}
	firm.Client.Disk(vault.FilingProofsDisk).AssertMissing(sourcePath)
	firm.Client.Disk(vault.DiskName).AssertMissing(doc.StoragePath)
	assertProofTombstone(t, firm, proof.ID)
}

func storeProofWithPendingSource(t *testing.T, firm *tests.Firm, admin *tests.Member, deadline models.Deadline, legalCase models.LegalCase) (models.FilingProof, models.VaultDocument, string) {
	t.Helper()

	ctx := firm.Client.Context()
	proof, err := vault.StoreFilingProof(ctx, deadline, legalCase, admin.User.ID, samplePDF, "PROTOCOLO-RETENCAO", date.Now(ctx).UTC())
	fatal(t, err)
	doc, err := vault.ByFilingProof(ctx, firm.Model.ID, proof.ID)
	if err != nil || doc == nil {
		t.Fatalf("ByFilingProof: %v", err)
	}

	return proof, *doc, markProofSourcePending(t, ctx, firm.Model.ID, deadline.ID, proof.ID)
}

func markProofSourcePending(t *testing.T, ctx context.Context, firmID, deadlineID, proofID int64) string {
	t.Helper()

	sourcePath := fmt.Sprintf("firms/%d/deadlines/%d/pending-legacy.pdf", firmID, deadlineID)
	fatal(t, storage.Use(vault.FilingProofsDisk).Put(ctx, sourcePath, samplePDF))
	_, err := db.Exec(ctx, `UPDATE filing_proofs SET source_cleanup_pending = TRUE, source_cleanup_disk = ?, source_cleanup_path = ?
		WHERE firm_id = ? AND id = ?`, vault.FilingProofsDisk, sourcePath, firmID, proofID)
	fatal(t, err)

	return sourcePath
}

func assertProofTombstone(t *testing.T, firm *tests.Firm, proofID int64) {
	t.Helper()

	ctx := firm.Client.Context()
	if link, err := vault.ByFilingProof(ctx, firm.Model.ID, proofID); err != nil || link != nil {
		t.Fatalf("expected nil vault link, got %+v (%v)", link, err)
	}
	erased, err := model.Find[models.FilingProof](ctx, proofID)
	if err != nil || erased.ErasedAt == nil {
		t.Fatalf("expected erased proof: %+v (%v)", erased, err)
	}
	if proto, err := vault.ProofProtocolNumber(ctx, &erased); err != nil || proto != "Documento eliminado" {
		t.Fatalf("protocol = %q (%v)", proto, err)
	}
	if reason, err := vault.ProofReturnReason(ctx, &erased); err != nil || reason != nil {
		t.Fatalf("reason = %v (%v)", reason, err)
	}
	assertErasedProofCalls(t, firm, &erased)
}

func assertErasedProofCalls(t *testing.T, firm *tests.Firm, erased *models.FilingProof) {
	t.Helper()

	ctx := firm.Client.Context()
	if _, err := vault.ProofContents(ctx, erased); !errors.Is(err, vault.ErrProofErased) {
		t.Fatalf("expected ErrProofErased, got %v", err)
	}
	if migrated, err := vault.MigrateOneProof(ctx, firm.Model.ID, erased.ID); err != nil || migrated {
		t.Fatalf("MigrateOneProof = %v (%v)", migrated, err)
	}
	if rotated, err := vault.RotateEncryptedFields(ctx); err != nil || rotated != 0 {
		t.Fatalf("RotateEncryptedFields = %d (%v)", rotated, err)
	}
}

func TestFilingProofMigrationIsResumableAndVerifiesPlaintextHash(t *testing.T) {
	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin()
	legalCase := firm.Case()
	deadline := firm.Deadline(legalCase.ID, func(d *models.Deadline) { d.Title = "Prazo do Cofre" })
	sourcePath := fmt.Sprintf("firms/%d/deadlines/%d/legacy.pdf", firm.Model.ID, deadline.ID)
	proof := firm.LegacyFilingProof(deadline.ID, admin, sourcePath, "PROTOCOLO-123", samplePDF)

	firm.Client.Command("vault:migrate-filing-proofs").AssertSuccessful()
	assertMigratedProofAndRetentionBlock(t, firm, admin, proof.ID, sourcePath)
	firm.Client.Command("vault:migrate-filing-proofs").AssertSuccessful()
	assertBadHashFailsMigration(t, firm, admin, deadline.ID)
}

func assertMigratedProofAndRetentionBlock(t *testing.T, firm *tests.Firm, admin *tests.Member, proofID int64, sourcePath string) {
	t.Helper()

	ctx := firm.Client.Context()
	migrated, err := model.Find[models.FilingProof](ctx, proofID)
	if err != nil || migrated.Disk != vault.DiskName || !strings.HasPrefix(migrated.StoragePath, fmt.Sprintf("firms/%d/documents/", firm.Model.ID)) {
		t.Fatalf("migrated = %+v (%v)", migrated, err)
	}
	firm.Client.Disk(vault.FilingProofsDisk).AssertMissing(sourcePath)
	doc, err := vault.ByFilingProof(ctx, firm.Model.ID, proofID)
	if err != nil || doc == nil {
		t.Fatalf("missing vault link: %v", err)
	}
	if plain, err := vault.Contents(ctx, doc); err != nil || !bytes.Equal(plain, samplePDF) {
		t.Fatalf("Contents = %v", err)
	}
	firm.Client.Disk(vault.DiskName).AssertExists(doc.StoragePath)
	res := tests.JSON(admin.Client()).Delete(fmt.Sprintf("%s/%d", vaultDocsPath, doc.ID))
	tests.AssertValidation422(t, res, "document")
}

func assertBadHashFailsMigration(t *testing.T, firm *tests.Firm, admin *tests.Member, deadlineID int64) {
	t.Helper()

	badPath := fmt.Sprintf("firms/%d/deadlines/%d/bad.pdf", firm.Model.ID, deadlineID)
	badProof := firm.LegacyFilingProof(deadlineID, admin, badPath, "PROTOCOLO-456", samplePDF, func(p *models.FilingProof) {
		p.Sha256 = strings.Repeat("0", 64)
	})
	firm.Client.Command("vault:migrate-filing-proofs").AssertFailed()
	firm.Client.Disk(vault.FilingProofsDisk).AssertExists(badPath)
	if link, err := vault.ByFilingProof(firm.Client.Context(), firm.Model.ID, badProof.ID); err != nil || link != nil {
		t.Fatalf("bad proof must not link to vault: %+v (%v)", link, err)
	}
}

func TestMigrationAndCaseResealingSerializeForALinkedLegacyProof(t *testing.T) {
	client := tests.New(t, withVaultDisks())
	ctx, firmID, adminID, legalCase, proof, doc, sourcePath := seedCommittedProofRace(t, client)
	migErr, sealErr := runMigrateAndSealRace(ctx, firmID, adminID, &legalCase, proof.ID)
	if migErr != nil || sealErr != nil {
		t.Fatalf("concurrent race failed: mig=%v seal=%v", migErr, sealErr)
	}
	assertResealedProofAndDeletedSource(t, client, ctx, proof.ID, &doc, sourcePath)
}

func runMigrateAndSealRace(ctx context.Context, firmID, adminID int64, legalCase *models.LegalCase, proofID int64) (error, error) {
	var wg sync.WaitGroup
	var migErr, sealErr error
	wg.Go(func() { _, migErr = vault.MigrateOneProof(db.Concurrent(ctx), firmID, proofID) })
	wg.Go(func() { sealErr = legalcase.Seal(db.Concurrent(ctx), legalCase, adminID) })
	wg.Wait()

	return migErr, sealErr
}

func assertResealedProofAndDeletedSource(t *testing.T, client *laraveltest.Client, ctx context.Context, proofID int64, doc *models.VaultDocument, sourcePath string) {
	t.Helper()

	resealed, err := model.Find[models.FilingProof](ctx, proofID)
	if err != nil || !resealed.IsEncrypted || resealed.SourceCleanupPending || resealed.Disk != doc.Disk || resealed.StoragePath != doc.StoragePath {
		t.Fatalf("resealed = %+v (%v)", resealed, err)
	}
	if proto, err := vault.ProofProtocolNumber(ctx, &resealed); err != nil || proto != "PROTOCOLO-RACE" {
		t.Fatalf("protocol = %q (%v)", proto, err)
	}
	if plain, err := vault.ProofContents(ctx, &resealed); err != nil || !bytes.Equal(plain, samplePDF) {
		t.Fatalf("contents = %v", err)
	}
	client.Disk(vault.FilingProofsDisk).AssertMissing(sourcePath)
}

func TestFilingProofMigrationRecoversAfterLinkCommitAndSerializesConcurrentRuns(t *testing.T) {
	client := tests.New(t, withVaultDisks())
	ctx, firmID, adminID, _, deadlineID := seedCommittedFirmCaseDeadline(t, client, "vault-recover")
	assertCrashRecoveryCleanup(t, client, ctx, firmID, adminID, deadlineID)
	assertConcurrentMigrateOne(t, client, ctx, firmID, adminID, deadlineID)
}

func assertCrashRecoveryCleanup(t *testing.T, client *laraveltest.Client, ctx context.Context, firmID, adminID, deadlineID int64) {
	t.Helper()

	sourcePath := fmt.Sprintf("firms/%d/deadlines/%d/pending.pdf", firmID, deadlineID)
	proof := insertCommittedProof(t, ctx, firmID, deadlineID, adminID, sourcePath, "PROTOCOLO-PENDENTE")
	linkPendingProofInTx(t, ctx, firmID, adminID, proof.ID, sourcePath)
	ok, err := vault.MigrateOneProof(ctx, firmID, proof.ID)
	if err != nil || !ok {
		t.Fatalf("MigrateOneProof = %v (%v)", ok, err)
	}
	client.Disk(vault.FilingProofsDisk).AssertMissing(sourcePath)
}

func linkPendingProofInTx(t *testing.T, ctx context.Context, firmID, adminID, proofID int64, sourcePath string) {
	t.Helper()

	docID, err := vault.ReserveDocumentID(ctx)
	fatal(t, err)
	prep, err := vault.PrepareDocument(ctx, firmID, docID, "Comprovante de protocolo", samplePDF)
	fatal(t, err)
	fatal(t, db.Transaction(ctx, func(ctx context.Context) error {
		in := vault.NewDocument{Title: "Comprovante de protocolo", Kind: "receipt", UploadedByID: &adminID, RetentionObligation: true, SourceFilingProofID: &proofID}
		if _, err := vault.InsertPrepared(ctx, prep, in, &proofID); err != nil {
			return err
		}
		_, err := db.Exec(ctx, "UPDATE filing_proofs SET disk=?, storage_path=?, source_cleanup_pending=TRUE, source_cleanup_disk=?, source_cleanup_path=? WHERE firm_id=? AND id=?",
			vault.DiskName, prep.StoragePath, vault.FilingProofsDisk, sourcePath, firmID, proofID)
		return err
	}))
}

func assertConcurrentMigrateOne(t *testing.T, client *laraveltest.Client, ctx context.Context, firmID, adminID, deadlineID int64) {
	t.Helper()

	concurrentPath := fmt.Sprintf("firms/%d/deadlines/%d/concurrent.pdf", firmID, deadlineID)
	proof := insertCommittedProof(t, ctx, firmID, deadlineID, adminID, concurrentPath, "PROTOCOLO-CONCORRENTE")
	ok1, ok2, err1, err2 := runConcurrentMigrations(ctx, firmID, proof.ID)
	if err1 != nil || err2 != nil || (!ok1 && !ok2) {
		t.Fatalf("concurrent migrate: ok=(%v,%v) err=(%v,%v)", ok1, ok2, err1, err2)
	}
	client.Disk(vault.FilingProofsDisk).AssertMissing(concurrentPath)
	if doc, err := vault.ByFilingProof(ctx, firmID, proof.ID); err != nil || doc == nil {
		t.Fatalf("expected vault link: %v", err)
	}
}

func runConcurrentMigrations(ctx context.Context, firmID, proofID int64) (bool, bool, error, error) {
	var wg sync.WaitGroup
	var ok1, ok2 bool
	var err1, err2 error
	wg.Go(func() { ok1, err1 = vault.MigrateOneProof(db.Concurrent(ctx), firmID, proofID) })
	wg.Go(func() { ok2, err2 = vault.MigrateOneProof(db.Concurrent(ctx), firmID, proofID) })
	wg.Wait()

	return ok1, ok2, err1, err2
}

func seedCommittedProofRace(t *testing.T, client *laraveltest.Client) (context.Context, int64, int64, models.LegalCase, models.FilingProof, models.VaultDocument, string) {
	t.Helper()

	ctx, firmID, adminID, legalCase, deadlineID := seedCommittedFirmCaseDeadline(t, client, "vault-race")
	sourcePath := fmt.Sprintf("firms/%d/deadlines/%d/race.pdf", firmID, deadlineID)
	proof := insertCommittedProof(t, ctx, firmID, deadlineID, adminID, sourcePath, "PROTOCOLO-RACE")
	doc, err := vault.StoreBytes(ctx, firmID, vault.NewDocument{
		Title: "Comprovante de protocolo", Kind: "receipt", LegalCaseID: &legalCase.ID,
		UploadedByID: &adminID, RetentionObligation: true, SourceFilingProofID: &proof.ID,
	}, samplePDF)
	fatal(t, err)

	return ctx, firmID, adminID, legalCase, proof, doc, sourcePath
}

func seedCommittedFirmCaseDeadline(t *testing.T, client *laraveltest.Client, slug string) (context.Context, int64, int64, models.LegalCase, int64) {
	t.Helper()

	ctx := db.Outside(client.Context())
	t.Cleanup(func() { cleanupCommittedVault(t, context.WithoutCancel(ctx), slug) })
	firmID := insertID(t, ctx, "INSERT INTO firms (name, slug) VALUES ('Vault Race', ?)", slug)
	adminID := insertID(t, ctx, "INSERT INTO users (name, email, password) VALUES ('Admin', ?, 'x')", slug+"@vault.test")
	legalCase := models.LegalCase{FirmID: firmID, Title: "Caso Race", Status: "active", CaseType: models.CaseTypeJudicial, ConfidentialityLevel: models.LevelNormal, Currency: "BRL"}
	fatal(t, model.Create(ctx, &legalCase))
	deadlineID := insertID(t, ctx, `INSERT INTO deadlines (firm_id, legal_case_id, kind, title, soft_deadline, fatal_deadline)
		VALUES (?, ?, 'procedural', 'Prazo Race', '2026-12-01', '2026-12-10')`, firmID, legalCase.ID)

	return ctx, firmID, adminID, legalCase, deadlineID
}

func insertCommittedProof(t *testing.T, ctx context.Context, firmID, deadlineID, adminID int64, path, proto string) models.FilingProof {
	t.Helper()

	fatal(t, storage.Use(vault.FilingProofsDisk).Put(ctx, path, samplePDF))
	sum := sha256.Sum256(samplePDF)
	proof := models.FilingProof{
		FirmID: firmID, DeadlineID: deadlineID, UploadedByID: &adminID, ProtocolNumber: proto,
		FiledAt: date.Now(ctx).UTC(), Disk: vault.FilingProofsDisk, StoragePath: path,
		Size: int64(len(samplePDF)), Mime: "application/pdf", Sha256: hex.EncodeToString(sum[:]),
	}
	fatal(t, model.Create(ctx, &proof))

	return proof
}

func cleanupCommittedVault(t *testing.T, ctx context.Context, slug string) {
	t.Helper()

	if err := db.Transaction(ctx, func(ctx context.Context) error {
		return execCommittedVaultCleanup(ctx, slug)
	}); err != nil {
		t.Errorf("cleanupCommittedVault: %v", err)
	}
}

type sqlStep struct {
	sql  string
	args []any
}

func execCommittedVaultCleanup(ctx context.Context, slug string) error {
	for _, s := range committedVaultCleanupSteps(slug) {
		if _, err := db.Exec(ctx, s.sql, s.args...); err != nil {
			return err
		}
	}

	return nil
}

func committedVaultCleanupSteps(slug string) []sqlStep {
	firmFilter := "SELECT id FROM firms WHERE slug = ?"
	return []sqlStep{
		{`ALTER TABLE vault_document_versions DISABLE TRIGGER vault_document_versions_immutable`, nil},
		{`ALTER TABLE vault_access_logs DISABLE TRIGGER vault_access_logs_append_only`, nil},
		{`ALTER TABLE access_reviews DISABLE TRIGGER access_reviews_append_only`, nil},
		{`DELETE FROM vault_access_logs WHERE firm_id IN (` + firmFilter + `)`, []any{slug}},
		{`DELETE FROM vault_document_versions WHERE firm_id IN (` + firmFilter + `)`, []any{slug}},
		{`DELETE FROM vault_documents WHERE firm_id IN (` + firmFilter + `)`, []any{slug}},
		{`DELETE FROM filing_proofs WHERE firm_id IN (` + firmFilter + `)`, []any{slug}},
		{`DELETE FROM deadlines WHERE firm_id IN (` + firmFilter + `)`, []any{slug}},
		{`DELETE FROM legal_cases WHERE firm_id IN (` + firmFilter + `)`, []any{slug}},
		{`DELETE FROM access_reviews WHERE firm_id IN (` + firmFilter + `)`, []any{slug}},
		{`DELETE FROM firms WHERE slug = ?`, []any{slug}},
		{`DELETE FROM users WHERE email = ?`, []any{slug + "@vault.test"}},
		{`ALTER TABLE access_reviews ENABLE TRIGGER access_reviews_append_only`, nil},
		{`ALTER TABLE vault_access_logs ENABLE TRIGGER vault_access_logs_append_only`, nil},
		{`ALTER TABLE vault_document_versions ENABLE TRIGGER vault_document_versions_immutable`, nil},
	}
}
