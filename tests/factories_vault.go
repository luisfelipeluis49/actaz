package tests

import (
	"crypto/sha256"
	"encoding/hex"

	"go.laravel.com/date"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// VaultDocument stores an encrypted document in the firm's Vault for tests.
func (f *Firm) VaultDocument(title string, actor *Member, data []byte, change ...func(*vault.NewDocument)) models.VaultDocument {
	f.T.Helper()

	var uploader *int64
	if actor != nil {
		uploader = &actor.User.ID
	}
	in := vault.NewDocument{Title: title, Kind: "other", UploadedByID: uploader}
	for _, apply := range change {
		apply(&in)
	}
	doc, err := vault.StoreBytes(f.Client.Context(), f.Model.ID, in, data)
	if err != nil {
		f.T.Fatalf("VaultDocument: %v", err)
	}

	return doc
}

// LegacyFilingProof writes a plaintext proof object on filing_proofs and inserts its row.
func (f *Firm) LegacyFilingProof(deadlineID int64, actor *Member, storagePath, proto string, data []byte, change ...func(*models.FilingProof)) models.FilingProof {
	f.T.Helper()

	if err := storage.Use(vault.FilingProofsDisk).Put(f.Client.Context(), storagePath, data); err != nil {
		f.T.Fatalf("LegacyFilingProof Put: %v", err)
	}
	sum := sha256.Sum256(data)
	row := models.FilingProof{
		FirmID: f.Model.ID, DeadlineID: deadlineID, UploadedByID: &actor.User.ID,
		ProtocolNumber: proto, FiledAt: date.Now(f.Client.Context()).UTC(),
		Disk: vault.FilingProofsDisk, StoragePath: storagePath, Size: int64(len(data)),
		Mime: "application/pdf", Sha256: hex.EncodeToString(sum[:]),
	}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}
