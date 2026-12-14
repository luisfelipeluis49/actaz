package vault

import (
	"context"
	"crypto/sha256"
	"database/sql"
	"encoding/hex"
	"errors"
	"fmt"
	"strings"

	"github.com/google/uuid"
	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// CompleteSourceCleanup deletes the legacy filing proof file after the Vault copy commits.
func CompleteSourceCleanup(ctx context.Context, proof *models.FilingProof) error {
	if !proof.SourceCleanupPending {
		return nil
	}
	if err := db.Transaction(ctx, func(ctx context.Context) error { return cleanupLockedProof(ctx, proof.FirmID, proof.ID) }); err != nil {
		return err
	}
	proof.SourceCleanupPending = false
	proof.SourceCleanupDisk, proof.SourceCleanupPath = nil, nil

	return nil
}

type cleanupRow struct {
	Pending    bool    `db:"source_cleanup_pending"`
	SourceDisk *string `db:"source_cleanup_disk"`
	SourcePath *string `db:"source_cleanup_path"`
	Size       int64   `db:"size"`
	Sha256     string  `db:"sha256"`
}

func cleanupLockedProof(ctx context.Context, firmID, proofID int64) error {
	row, err := db.SelectOne[cleanupRow](ctx, `SELECT source_cleanup_pending, source_cleanup_disk, source_cleanup_path, size, sha256
		FROM filing_proofs WHERE firm_id = ? AND id = ? FOR UPDATE`, firmID, proofID)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}
	if err != nil || !row.Pending {
		return err
	}
	doc, err := verifiedLinkedDoc(ctx, firmID, proofID, row.Size, row.Sha256)
	if err != nil {
		return err
	}
	if err := deleteLegacyObject(ctx, row, doc); err != nil {
		return err
	}
	_, err = db.Exec(ctx, clearCleanupSQL, firmID, proofID)

	return err
}

const clearCleanupSQL = `UPDATE filing_proofs SET source_cleanup_pending = FALSE, source_cleanup_disk = NULL, source_cleanup_path = NULL
	WHERE firm_id = ? AND id = ? AND source_cleanup_pending = TRUE`

func verifiedLinkedDoc(ctx context.Context, firmID, proofID, size int64, sum string) (*models.VaultDocument, error) {
	doc, err := ByFilingProof(ctx, firmID, proofID)
	if err != nil || doc == nil {
		return nil, errIntegrity
	}
	data, err := Contents(ctx, doc)
	if err != nil || int64(len(data)) != size || shaHex(data) != sum {
		return nil, errIntegrity
	}

	return doc, nil
}

func deleteLegacyObject(ctx context.Context, row cleanupRow, doc *models.VaultDocument) error {
	if row.SourceDisk == nil || row.SourcePath == nil {
		return errIntegrity
	}
	if *row.SourceDisk != doc.Disk || *row.SourcePath != doc.StoragePath {
		if *row.SourceDisk != DiskName && *row.SourceDisk != FilingProofsDisk {
			return errIntegrity
		}
		return storage.Use(*row.SourceDisk).Delete(ctx, *row.SourcePath)
	}

	return nil
}

// ResealForCase is the legalcase.SealHook that keeps linked filing proofs aligned with case secrecy.
func ResealForCase(ctx context.Context, firmID, caseID int64, sealed bool) error {
	proofIDs, err := db.Select[int64](ctx, `SELECT fp.id FROM filing_proofs fp
		JOIN deadlines d ON d.id = fp.deadline_id AND d.firm_id = fp.firm_id
		WHERE fp.firm_id = ? AND d.legal_case_id = ? AND fp.erased_at IS NULL`, firmID, caseID)
	if err != nil {
		return err
	}
	for _, proofID := range proofIDs {
		if err := resealProofLoop(ctx, firmID, proofID, sealed); err != nil {
			return err
		}
	}

	return nil
}

func resealProofLoop(ctx context.Context, firmID, proofID int64, sealed bool) error {
	for {
		step, err := db.TransactionValue(ctx, func(ctx context.Context) (resealStep, error) {
			return resealOne(ctx, firmID, proofID, sealed)
		})
		if err != nil {
			return err
		}
		if done, err := handleResealStep(ctx, firmID, proofID, step); err != nil || done {
			return err
		}
	}
}

func handleResealStep(ctx context.Context, firmID, proofID int64, step resealStep) (bool, error) {
	switch {
	case step.done:
		return true, nil
	case step.migrate:
		_, err := MigrateOneProof(ctx, firmID, proofID)
		return false, err
	case step.oldPath != "":
		return true, storage.Use(step.oldDisk).Delete(ctx, step.oldPath)
	default:
		return false, nil
	}
}

type resealStep struct {
	done    bool
	migrate bool
	oldDisk string
	oldPath string
}

type linkedStorage struct {
	Disk string `db:"disk"`
	Path string `db:"storage_path"`
}

func resealOne(ctx context.Context, firmID, proofID int64, sealed bool) (resealStep, error) {
	proof, err := lockProof(ctx, firmID, proofID)
	if err != nil {
		return resealStep{}, err
	}
	if proof.ErasedAt != nil {
		return resealStep{done: true}, nil
	}
	links, err := db.Select[linkedStorage](ctx, "SELECT disk, storage_path FROM vault_documents WHERE firm_id = ? AND source_filing_proof_id = ?", firmID, proofID)
	if err != nil {
		return resealStep{}, err
	}
	if len(links) > 0 {
		return resealLinkedProof(ctx, &proof, links[0], sealed)
	}

	return resealUnlinkedProof(ctx, &proof, sealed)
}

func resealLinkedProof(ctx context.Context, proof *models.FilingProof, link linkedStorage, sealed bool) (resealStep, error) {
	if proof.SourceCleanupPending || proof.Disk != link.Disk || proof.StoragePath != link.Path {
		return resealStep{migrate: true}, nil
	}
	if proof.IsEncrypted == sealed {
		return resealStep{done: true}, nil
	}

	return updateSealedProofFields(ctx, proof, sealed)
}

func updateSealedProofFields(ctx context.Context, proof *models.FilingProof, sealed bool) (resealStep, error) {
	proto, reason, err := transformProofStrings(ctx, proof, sealed)
	if err != nil {
		return resealStep{}, err
	}
	_, err = db.Exec(ctx, `UPDATE filing_proofs SET protocol_number = ?, return_reason = ?, is_encrypted = ?, updated_at = ?
		WHERE firm_id = ? AND id = ?`, proto, reason, sealed, date.Now(ctx).UTC(), proof.FirmID, proof.ID)

	return resealStep{done: err == nil}, err
}

func resealUnlinkedProof(ctx context.Context, proof *models.FilingProof, sealed bool) (resealStep, error) {
	if proof.SourceCleanupPending {
		return resealStep{}, errIntegrity
	}
	if proof.IsEncrypted == sealed {
		return resealStep{done: true}, nil
	}

	return rewriteUnlinkedProofObject(ctx, proof, sealed)
}

func rewriteUnlinkedProofObject(ctx context.Context, proof *models.FilingProof, sealed bool) (resealStep, error) {
	plain, err := ProofContents(ctx, proof)
	if err != nil {
		return resealStep{}, err
	}
	newPath, err := putTransformedProofObject(ctx, proof, plain, sealed)
	if err != nil {
		return resealStep{}, err
	}
	proto, reason, err := transformProofStrings(ctx, proof, sealed)
	if err != nil {
		return resealStep{}, err
	}
	_, err = db.Exec(ctx, updateResealedProofSQL, proof.Disk, newPath, proto, reason, sealed, date.Now(ctx).UTC(), proof.FirmID, proof.ID)

	return resealStep{oldDisk: proof.Disk, oldPath: proof.StoragePath}, err
}

const updateResealedProofSQL = `UPDATE filing_proofs SET disk = ?, storage_path = ?, protocol_number = ?, return_reason = ?, is_encrypted = ?, updated_at = ?
	WHERE firm_id = ? AND id = ?`

func putTransformedProofObject(ctx context.Context, proof *models.FilingProof, plain []byte, sealed bool) (string, error) {
	dir := parentPath(proof.StoragePath)
	id := strings.ReplaceAll(uuid.NewString(), "-", "")
	if sealed {
		return putSealedLegacyObject(ctx, proof.Disk, dir+"/"+id+".bin", plain)
	}
	path := fmt.Sprintf("%s/%s.%s", dir, id, DownloadExtension(proof.Mime))

	return path, storage.Use(proof.Disk).Put(ctx, path, plain)
}

func parentPath(path string) string {
	if last := strings.LastIndex(path, "/"); last >= 0 {
		return path[:last]
	}

	return ""
}

func putSealedLegacyObject(ctx context.Context, disk, path string, plain []byte) (string, error) {
	enc, err := crypt.EncryptString(ctx, hex.EncodeToString(plain))
	if err != nil {
		return "", err
	}

	return path, storage.Use(disk).Put(ctx, path, []byte(enc))
}

func transformProofStrings(ctx context.Context, proof *models.FilingProof, sealed bool) (string, *string, error) {
	proto, err := ProofProtocolNumber(ctx, proof)
	if err != nil {
		return "", nil, err
	}
	reason, err := ProofReturnReason(ctx, proof)
	if err != nil {
		return "", nil, err
	}
	protoOut, err := sealStringIf(ctx, sealed, proto)
	if err != nil {
		return "", nil, err
	}
	reasonOut, err := sealPtrIf(ctx, sealed, reason)

	return protoOut, reasonOut, err
}

func sealPtrIf(ctx context.Context, sealed bool, value *string) (*string, error) {
	if value == nil {
		return nil, nil
	}
	out, err := sealStringIf(ctx, sealed, *value)

	return &out, err
}

func matchesProofDigest(proof *models.FilingProof, data []byte) bool {
	return int64(len(data)) == proof.Size && shaHex(data) == proof.Sha256
}

func shaHex(data []byte) string {
	sum := sha256.Sum256(data)

	return hex.EncodeToString(sum[:])
}
