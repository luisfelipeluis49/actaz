package vault

import (
	"context"
	"database/sql"
	"errors"
	"strings"
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/stallperiods"
)

const (
	retentionYears = 5
	erasedSha256   = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
)

var defaultRetentionYears = map[string]int{
	"petition": 5, "evidence": 5, "power_of_attorney": 5, "contract": 5, "receipt": 5, "other": 5,
}

var allowedTransitions = map[string][]string{
	models.StateEmRevisao:    {models.StateRascunho, models.StateAprovado},
	models.StateAprovado:     {models.StateEmAssinatura, models.StateAssinado, models.StateArquivado, models.StateRascunho},
	models.StateEmAssinatura: {models.StateAssinado, models.StateAprovado, models.StateRascunho},
	models.StateAssinado:     {models.StateArquivado, models.StateRetencao},
	models.StateArquivado:    {models.StateRetencao, models.StateRascunho, models.StateEmAssinatura},
	models.StateRetencao:     {models.StateArquivado},
	models.StateDescartado:   {},
}

// AllowedNextStates returns the GED transitions valid from fromState.
func AllowedNextStates(fromState string, requiresReview bool) []string {
	if fromState == models.StateSolicitado {
		return solicitadoTransitions(requiresReview)
	}
	if fromState == models.StateRascunho {
		return rascunhoTransitions(requiresReview)
	}
	if next, ok := allowedTransitions[fromState]; ok {
		return append([]string{}, next...)
	}

	return []string{}
}

func solicitadoTransitions(requiresReview bool) []string {
	if requiresReview {
		return []string{models.StateRascunho, models.StateEmRevisao}
	}

	return []string{models.StateRascunho, models.StateEmRevisao, models.StateArquivado}
}

func rascunhoTransitions(requiresReview bool) []string {
	if requiresReview {
		return []string{models.StateEmRevisao}
	}

	return []string{models.StateEmRevisao, models.StateAprovado, models.StateArquivado}
}

// DigitizationInput holds Decreto 10.278/2020 metadata for digitized documents.
type DigitizationInput struct {
	Origin       string
	DigitizedAt  *date.Date
	ByName       string
	DocumentType string
	Process      string
}

// SaveDigitizationMetadata updates Decreto 10.278/2020 fields on a Vault document.
func SaveDigitizationMetadata(ctx context.Context, firmID, docID int64, in DigitizationInput) error {
	if in.Origin != models.OriginDigitalizado {
		return clearDigitization(ctx, firmID, docID)
	}
	if in.DigitizedAt == nil {
		return httperr.Field("digitized_at", "Informe a data da digitalização (Decreto 10.278/2020).")
	}
	byName, proc, err := encryptDigitizationFields(ctx, in)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, saveDigitizedSQL, *in.DigitizedAt, byName, strings.TrimSpace(in.DocumentType), proc, date.Now(ctx).UTC(), firmID, docID)

	return err
}

const saveDigitizedSQL = `UPDATE vault_documents SET document_origin = 'digitalizado', digitized_at = ?,
	digitized_by_name_encrypted = ?, digitization_document_type = ?, digitization_process_encrypted = ?, updated_at = ?
	WHERE firm_id = ? AND id = ? AND erased_at IS NULL AND lifecycle_state <> 'descartado'`

func encryptDigitizationFields(ctx context.Context, in DigitizationInput) (string, string, error) {
	byName, err := crypt.EncryptString(ctx, strings.TrimSpace(in.ByName))
	if err != nil {
		return "", "", err
	}
	proc, err := crypt.EncryptString(ctx, strings.TrimSpace(in.Process))

	return byName, proc, err
}

func clearDigitization(ctx context.Context, firmID, docID int64) error {
	_, err := db.Exec(ctx, `UPDATE vault_documents SET document_origin = 'nato_digital', digitized_at = NULL,
		digitized_by_name_encrypted = NULL, digitization_document_type = NULL, digitization_process_encrypted = NULL, updated_at = ?
		WHERE firm_id = ? AND id = ? AND erased_at IS NULL AND lifecycle_state <> 'descartado'`,
		date.Now(ctx).UTC(), firmID, docID)

	return err
}

// RecomputeCaseRetention updates retention_ends_on on archived/retained case docs.
func RecomputeCaseRetention(ctx context.Context, firmID, caseID int64, status string, closedOn *date.Date) error {
	if (status != "closed" && status != "archived") || closedOn == nil {
		_, err := db.Exec(ctx, `UPDATE vault_documents SET retention_ends_on = NULL, updated_at = ?
			WHERE firm_id = ? AND legal_case_id = ? AND erased_at IS NULL`, date.Now(ctx).UTC(), firmID, caseID)
		return err
	}
	docs, err := lockedCaseDocsForRetention(ctx, firmID, caseID)
	if err != nil {
		return err
	}
	for _, doc := range docs {
		if err := applyDocRetention(ctx, firmID, doc.ID, doc.Kind, *closedOn); err != nil {
			return err
		}
	}

	return nil
}

type retentionDocRow struct {
	ID   int64  `db:"id"`
	Kind string `db:"kind"`
}

func lockedCaseDocsForRetention(ctx context.Context, firmID, caseID int64) ([]retentionDocRow, error) {
	return db.Select[retentionDocRow](ctx, `SELECT id, kind FROM vault_documents
		WHERE firm_id = ? AND legal_case_id = ? AND erased_at IS NULL
		AND lifecycle_state IN ('arquivado', 'retencao') FOR UPDATE`, firmID, caseID)
}

func applyDocRetention(ctx context.Context, firmID, docID int64, kind string, closedOn date.Date) error {
	years, err := retentionYearsForKind(ctx, firmID, kind)
	if err != nil {
		return err
	}
	endsOn := stallperiods.AddYears(closedOn, max(years, retentionYears))
	now := date.Now(ctx).UTC()
	_, err = db.Exec(ctx, `UPDATE vault_documents SET retention_ends_on = ?, archived_at = COALESCE(archived_at, ?), updated_at = ?
		WHERE firm_id = ? AND id = ?`, endsOn, now, now, firmID, docID)

	return err
}

func retentionYearsForKind(ctx context.Context, firmID int64, kind string) (int, error) {
	years, err := db.SelectOne[int](ctx, "SELECT retention_years FROM vault_retention_policies WHERE firm_id = ? AND document_kind = ?", firmID, kind)
	if errors.Is(err, sql.ErrNoRows) {
		if def, ok := defaultRetentionYears[kind]; ok {
			return def, nil
		}
		return retentionYears, nil
	}

	return years, err
}

// StoredObject identifies a stored ciphertext object on a Vault disk.
type StoredObject struct {
	Disk string `db:"disk"`
	Path string `db:"storage_path"`
}

type proofRef struct {
	FirmID int64 `db:"firm_id"`
	ID     int64 `db:"id"`
}

// PurgeCase runs retention erasure for one eligible closed case's Vault docs and filing proofs.
func PurgeCase(ctx context.Context, today date.Date, legalCase *models.LegalCase) (int64, error) {
	cutoff := retentionCutoff(today)
	if err := migratePendingProofsForCase(ctx, legalCase.FirmID, legalCase.ID, cutoff); err != nil {
		return 0, err
	}
	var objects []StoredObject
	var erased int64
	err := db.Transaction(ctx, func(ctx context.Context) error {
		var txErr error
		erased, objects, txErr = purgeCaseInTx(ctx, legalCase.FirmID, legalCase.ID, cutoff, today)
		return txErr
	})
	if err != nil {
		return 0, err
	}
	DeleteStoredObjects(ctx, objects)

	return erased, nil
}

func retentionCutoff(today date.Date) date.Date {
	candidate := stallperiods.AddYears(today, -retentionYears)
	prev := stallperiods.AddDays(candidate, -1)
	if !stallperiods.AddYears(prev, retentionYears).Before(today) {
		return prev
	}

	return candidate
}

func migratePendingProofsForCase(ctx context.Context, firmID, caseID int64, cutoff date.Date) error {
	pending, err := db.Select[proofRef](ctx, `SELECT fp.firm_id, fp.id FROM filing_proofs fp
		JOIN vault_documents d ON d.firm_id = fp.firm_id AND d.source_filing_proof_id = fp.id
		JOIN legal_cases c ON c.id = d.legal_case_id AND c.firm_id = d.firm_id
		WHERE d.erased_at IS NULL AND c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL
		  AND c.closed_on < ? AND c.id = ? AND c.firm_id = ? AND fp.erased_at IS NULL
		  AND (fp.source_cleanup_pending OR fp.disk <> d.disk OR fp.storage_path <> d.storage_path)
		ORDER BY fp.firm_id, fp.id`, cutoff, caseID, firmID)
	if err != nil {
		return err
	}
	for _, ref := range pending {
		if _, err := MigrateOneProof(ctx, ref.FirmID, ref.ID); err != nil {
			return err
		}
	}

	return nil
}

func purgeCaseInTx(ctx context.Context, firmID, caseID int64, cutoff, today date.Date) (int64, []StoredObject, error) {
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.erasure', 'on', true)"); err != nil {
		return 0, nil, err
	}
	if err := lockEligibleProofs(ctx, firmID, caseID, cutoff, today); err != nil {
		return 0, nil, err
	}
	vers, err := eraseCaseVersions(ctx, firmID, caseID, cutoff, today)
	if err != nil {
		return 0, nil, err
	}
	docs, err := eraseCaseDocuments(ctx, firmID, caseID, cutoff, today)
	if err != nil {
		return 0, nil, err
	}
	err = purgeRelatedDraftsAndRag(ctx, firmID, caseID, cutoff)

	return int64(len(docs)), append(docs, vers...), err
}

func lockEligibleProofs(ctx context.Context, firmID, caseID int64, cutoff, today date.Date) error {
	_, err := db.Select[proofRef](ctx, lockEligibleProofsSQL, cutoff, caseID, firmID, today)

	return err
}

const lockEligibleProofsSQL = `SELECT fp.firm_id, fp.id FROM filing_proofs fp
	JOIN vault_documents d ON d.firm_id = fp.firm_id AND d.source_filing_proof_id = fp.id
	JOIN legal_cases c ON c.id = d.legal_case_id AND c.firm_id = d.firm_id
	WHERE d.erased_at IS NULL AND c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL
	  AND c.closed_on < ? AND c.id = ? AND c.firm_id = ? AND NOT d.legal_hold
	  AND (d.retention_ends_on IS NULL OR d.retention_ends_on < ?) AND fp.erased_at IS NULL
	ORDER BY fp.firm_id, fp.id FOR UPDATE OF fp`

func eraseCaseVersions(ctx context.Context, firmID, caseID int64, cutoff, today date.Date) ([]StoredObject, error) {
	objects, err := db.Select[StoredObject](ctx, selectEraseVersionsSQL, cutoff, caseID, firmID, today)
	if err != nil || len(objects) == 0 {
		return objects, err
	}
	now := date.Now(ctx).UTC()
	_, err = db.Exec(ctx, updateEraseVersionsSQL, now, cutoff, caseID, firmID, today)

	return objects, err
}

const selectEraseVersionsSQL = `SELECT v.disk, v.storage_path FROM vault_document_versions v
	JOIN vault_documents d ON d.firm_id = v.firm_id AND d.id = v.document_id
	JOIN legal_cases c ON c.id = d.legal_case_id AND c.firm_id = d.firm_id
	WHERE d.erased_at IS NULL AND v.erased_at IS NULL AND c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL
	  AND c.closed_on < ? AND c.id = ? AND c.firm_id = ? AND NOT d.legal_hold
	  AND (d.retention_ends_on IS NULL OR d.retention_ends_on < ?)
	  AND (d.source_filing_proof_id IS NULL OR EXISTS (
		SELECT 1 FROM filing_proofs fp WHERE fp.firm_id = d.firm_id AND fp.id = d.source_filing_proof_id
		  AND fp.erased_at IS NULL AND fp.source_cleanup_pending = FALSE AND fp.disk = d.disk AND fp.storage_path = d.storage_path
	  )) FOR UPDATE OF v`

const updateEraseVersionsSQL = `UPDATE vault_document_versions v
	SET data_key_encrypted = '', change_note_encrypted = NULL,
		storage_path = 'erased/versions/' || v.firm_id::text || '/' || v.id::text, erased_at = ?
	FROM vault_documents d, legal_cases c
	WHERE v.firm_id = d.firm_id AND v.document_id = d.id AND c.id = d.legal_case_id AND c.firm_id = d.firm_id
	  AND d.erased_at IS NULL AND v.erased_at IS NULL AND c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL
	  AND c.closed_on < ? AND c.id = ? AND c.firm_id = ? AND NOT d.legal_hold
	  AND (d.retention_ends_on IS NULL OR d.retention_ends_on < ?)
	  AND (d.source_filing_proof_id IS NULL OR EXISTS (
		SELECT 1 FROM filing_proofs fp WHERE fp.firm_id = d.firm_id AND fp.id = d.source_filing_proof_id
		  AND fp.erased_at IS NULL AND fp.source_cleanup_pending = FALSE AND fp.disk = d.disk AND fp.storage_path = d.storage_path
	  ))`

func eraseCaseDocuments(ctx context.Context, firmID, caseID int64, cutoff, today date.Date) ([]StoredObject, error) {
	now := date.Now(ctx).UTC()

	return db.Select[StoredObject](ctx, eraseCaseDocumentsSQL,
		cutoff, caseID, firmID, today, now, erasedSha256, now, erasedSha256, now, now, now)
}

const eraseCaseDocumentsSQL = `WITH eligible AS (
	SELECT d.firm_id, d.id, d.disk, d.storage_path, d.source_filing_proof_id
	FROM vault_documents d JOIN legal_cases c ON c.id = d.legal_case_id AND c.firm_id = d.firm_id
	WHERE d.erased_at IS NULL AND c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL
	  AND c.closed_on < ? AND c.id = ? AND c.firm_id = ? AND NOT d.legal_hold
	  AND (d.retention_ends_on IS NULL OR d.retention_ends_on < ?)
	  AND (d.source_filing_proof_id IS NULL OR EXISTS (
		SELECT 1 FROM filing_proofs fp WHERE fp.firm_id = d.firm_id AND fp.id = d.source_filing_proof_id
		  AND fp.erased_at IS NULL AND fp.source_cleanup_pending = FALSE AND fp.disk = d.disk AND fp.storage_path = d.storage_path
	  ))
), erased_proofs AS (
	UPDATE filing_proofs fp SET erased_at = ?, protocol_number = '', return_reason = NULL,
		disk = 'vault', storage_path = 'erased/proofs/' || fp.firm_id::text || '/' || fp.id::text,
		size = 1, mime = 'application/pdf', sha256 = ?, is_encrypted = FALSE,
		source_cleanup_pending = FALSE, source_cleanup_disk = NULL, source_cleanup_path = NULL, updated_at = ?
	FROM eligible e WHERE e.firm_id = fp.firm_id AND e.source_filing_proof_id = fp.id AND fp.erased_at IS NULL
	RETURNING fp.firm_id, fp.id
)
UPDATE vault_documents d SET title_encrypted = '', kind = 'other', legal_case_id = NULL, contact_id = NULL,
	uploaded_by_id = NULL, retention_obligation = FALSE, lifecycle_state = 'descartado',
	digitized_by_name_encrypted = NULL, digitization_process_encrypted = NULL, legal_hold_reason_encrypted = NULL,
	storage_path = 'erased/' || d.firm_id::text || '/' || d.id::text, data_key_encrypted = '',
	mime_type = 'application/pdf', size_bytes = 1, sha256 = ?, source_filing_proof_id = NULL,
	transcript_encrypted = NULL, transcript_model = NULL, transcribed_at = NULL,
	external_connector = NULL, external_drive_id = NULL, external_item_id = NULL, external_etag = NULL,
	deleted_at = COALESCE(d.deleted_at, ?), updated_at = ?, erased_at = ?
FROM eligible e WHERE d.firm_id = e.firm_id AND d.id = e.id
  AND (e.source_filing_proof_id IS NULL OR EXISTS (SELECT 1 FROM erased_proofs p WHERE p.firm_id = e.firm_id AND p.id = e.source_filing_proof_id))
RETURNING e.disk, e.storage_path`

func purgeRelatedDraftsAndRag(ctx context.Context, firmID, caseID int64, cutoff date.Date) error {
	now := date.Now(ctx).UTC()
	if err := scrubTemplateGenerations(ctx, firmID, caseID, cutoff, now); err != nil {
		return err
	}
	if err := scrubCaseDocumentValidations(ctx, firmID, caseID, cutoff, now); err != nil {
		return err
	}
	_, err := db.Exec(ctx, `DELETE FROM rag_chunks rc WHERE rc.firm_id = ? AND rc.source_type = 'vault_document' AND EXISTS (
		SELECT 1 FROM vault_documents d WHERE d.firm_id = rc.firm_id AND d.id = rc.source_id AND (d.erased_at IS NOT NULL OR d.deleted_at IS NOT NULL)
	)`, firmID)

	return err
}

func scrubCaseDocumentValidations(ctx context.Context, firmID, caseID int64, cutoff date.Date, now time.Time) error {
	textEnc, err := crypt.EncryptString(ctx, "[eliminado]")
	if err != nil {
		return err
	}
	issuesEnc, err := crypt.EncryptString(ctx, `["[eliminado]"]`)
	if err != nil {
		return err
	}
	if _, err := db.Exec(ctx, scrubCaseValidationResultsSQL, issuesEnc, textEnc, cutoff, caseID, firmID); err != nil {
		return err
	}
	_, err = db.Exec(ctx, scrubCaseRequirementsSQL, textEnc, textEnc, now, cutoff, caseID, firmID)

	return err
}

const scrubCaseValidationResultsSQL = `UPDATE document_validation_results r
	SET issues_json_encrypted = ?, summary_encrypted = CASE WHEN r.summary_encrypted IS NOT NULL THEN ? ELSE NULL END,
		detected_issue_date = NULL, detected_expiry_date = NULL
	FROM document_requirements req, legal_cases c
	WHERE r.firm_id = req.firm_id AND r.requirement_id = req.id AND req.firm_id = c.firm_id AND req.legal_case_id = c.id
	  AND c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL AND c.closed_on < ? AND c.id = ? AND c.firm_id = ?`

const scrubCaseRequirementsSQL = `UPDATE document_requirements req
	SET label_encrypted = ?, review_notes_encrypted = CASE WHEN req.review_notes_encrypted IS NOT NULL THEN ? ELSE NULL END,
		updated_at = ?
	FROM legal_cases c
	WHERE req.firm_id = c.firm_id AND req.legal_case_id = c.id
	  AND c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL AND c.closed_on < ? AND c.id = ? AND c.firm_id = ?`

func scrubTemplateGenerations(ctx context.Context, firmID, caseID int64, cutoff date.Date, now time.Time) error {
	_, err := db.Exec(ctx, `UPDATE document_generations g SET values_encrypted = NULL, scrubbed_at = ?
		WHERE g.values_encrypted IS NOT NULL AND (
			EXISTS (SELECT 1 FROM vault_documents d WHERE d.firm_id = g.firm_id AND d.id = g.vault_document_id AND d.erased_at IS NOT NULL)
			OR (g.vault_document_id IS NULL AND EXISTS (SELECT 1 FROM legal_cases c WHERE c.id = g.legal_case_id
				AND c.firm_id = g.firm_id AND c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL
				AND c.closed_on < ? AND c.id = ? AND c.firm_id = ?))
		)`, now, cutoff, caseID, firmID)

	return err
}

// DeleteStoredObjects removes erased encrypted blobs from Vault disks after commit.
func DeleteStoredObjects(ctx context.Context, objects []StoredObject) {
	for _, obj := range objects {
		if obj.Disk == DiskName || obj.Disk == FilingProofsDisk {
			_ = storage.Use(obj.Disk).Delete(ctx, obj.Path)
		}
	}
}
