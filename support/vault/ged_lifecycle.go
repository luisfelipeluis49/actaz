package vault

import (
	"context"
	"database/sql"
	"errors"
	"net/http"
	"slices"
	"strings"
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/sod"
	"github.com/luisfelipeluis49/actaz/support/stallperiods"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// TransitionInput describes a GED lifecycle transition request.
type TransitionInput struct {
	ToState               string
	ExpectedRevision      int64
	Reason                *string
	OutsidePlatformSigned bool
	ViaSigningFlow        bool
}

type lockedLifecycleDoc struct {
	LifecycleState string `db:"lifecycle_state"`
	RequiresReview bool   `db:"requires_review"`
	DraftAuthorID  *int64 `db:"draft_author_id"`
	UploadedByID   *int64 `db:"uploaded_by_id"`
	Revision       int64  `db:"revision"`
	Kind           string `db:"kind"`
	LegalCaseID    *int64 `db:"legal_case_id"`
}

// TransitionDocument advances or rolls back a Vault document's GED lifecycle state under FOR UPDATE.
func TransitionDocument(ctx context.Context, firmID, docID, actorUserID int64, in TransitionInput) (models.VaultDocument, error) {
	if in.ToState == models.StateDescartado {
		return models.VaultDocument{}, httperr.Field("lifecycle_state", "O estado descartado só pode ser definido pelo fluxo de eliminação com aprovação dupla.")
	}
	today := date.Of(date.Now(ctx).In(zone.Location))
	doc, err := db.TransactionValue(ctx, func(ctx context.Context) (models.VaultDocument, error) {
		return transitionInTx(ctx, firmID, docID, actorUserID, in, today)
	})
	if errors.Is(err, sod.ErrRefused) {
		if logErr := sod.LogRefusal(ctx, firmID, actorUserID, sod.DocumentApprove, "VaultDocument", docID); logErr != nil {
			return models.VaultDocument{}, logErr
		}
		return models.VaultDocument{}, httperr.Field("lifecycle_state", sod.DocumentApprove.Refusal)
	}

	return doc, err
}

func transitionInTx(ctx context.Context, firmID, docID, actorUserID int64, in TransitionInput, today date.Date) (models.VaultDocument, error) {
	doc, err := lockForTransition(ctx, firmID, docID, in.ExpectedRevision)
	if err != nil {
		return models.VaultDocument{}, err
	}
	if err := validateTransitionTarget(ctx, firmID, docID, actorUserID, doc, in); err != nil {
		return models.VaultDocument{}, err
	}
	reasonEnc, outsideSigned, err := resolveTransitionReason(ctx, in)
	if err != nil {
		return models.VaultDocument{}, err
	}
	if err := applyTransitionUpdate(ctx, firmID, docID, actorUserID, doc, in.ToState, today, reasonEnc, outsideSigned); err != nil {
		return models.VaultDocument{}, err
	}

	return model.Query[models.VaultDocument]().WhereEq("firm_id", firmID).WhereEq("id", docID).First(ctx)
}

func lockForTransition(ctx context.Context, firmID, docID, expectedRevision int64) (lockedLifecycleDoc, error) {
	doc, err := db.SelectOne[lockedLifecycleDoc](ctx, `SELECT lifecycle_state, requires_review, draft_author_id,
		uploaded_by_id, revision, kind, legal_case_id FROM vault_documents
		WHERE firm_id = ? AND id = ? AND deleted_at IS NULL AND erased_at IS NULL FOR UPDATE`, firmID, docID)
	if errors.Is(err, sql.ErrNoRows) {
		return lockedLifecycleDoc{}, httperr.NotFound()
	}
	if err != nil {
		return lockedLifecycleDoc{}, err
	}
	if err := ensureNoOpenSignatureRequest(ctx, firmID, docID); err != nil {
		return lockedLifecycleDoc{}, err
	}
	if doc.Revision != expectedRevision {
		return lockedLifecycleDoc{}, &web.Error{Status: http.StatusConflict, Message: "Este documento foi atualizado em outra aba. Recarregue a página antes de continuar."}
	}

	return doc, nil
}

func validateTransitionTarget(ctx context.Context, firmID, docID, actorUserID int64, doc lockedLifecycleDoc, in TransitionInput) error {
	if doc.LifecycleState == models.StateDescartado {
		return httperr.Field("lifecycle_state", "Documentos descartados não podem sofrer novas transições.")
	}
	_, firmRev, err := SecurityDefaults(ctx, firmID)
	if err != nil {
		return err
	}
	requiresReview := doc.RequiresReview || firmRev
	if !slices.Contains(AllowedNextStates(doc.LifecycleState, requiresReview), in.ToState) {
		return transitionDeniedErr(requiresReview, in.ToState)
	}
	if in.ToState == models.StateAprovado {
		return enforceApprovalSoD(ctx, firmID, docID, actorUserID, doc)
	}

	return nil
}

func transitionDeniedErr(requiresReview bool, toState string) error {
	if requiresReview && (toState == models.StateAprovado || toState == models.StateArquivado) {
		return httperr.Field("lifecycle_state", "Este documento exige revisão prévia (em revisão) antes de ser aprovado ou arquivado.")
	}

	return httperr.Field("lifecycle_state", "Transição de ciclo de vida não permitida a partir do estado atual.")
}

func enforceApprovalSoD(ctx context.Context, firmID, docID, actorUserID int64, doc lockedLifecycleDoc) error {
	approvers, err := countFirmApprovers(ctx, firmID)
	if err != nil {
		return err
	}
	author := doc.DraftAuthorID
	if author == nil {
		author = doc.UploadedByID
	}
	if approvers > 1 {
		return sod.CheckInTx(ctx, firmID, actorUserID, author, sod.DocumentApprove, "VaultDocument", docID)
	}
	if author != nil && *author == actorUserID {
		return recordSmallFirmRelaxed(ctx, firmID, docID, actorUserID, approvers)
	}

	return nil
}

func countFirmApprovers(ctx context.Context, firmID int64) (int64, error) {
	return db.SelectOne[int64](ctx, `SELECT COUNT(DISTINCT fu.user_id) FROM firm_user fu
		JOIN profile_permission pp ON pp.profile_id = fu.profile_id
		JOIN permissions p ON p.id = pp.permission_id
		WHERE fu.firm_id = ? AND fu.active = TRUE AND fu.status = 'ativo' AND fu.removed_at IS NULL AND p.key = ?`,
		firmID, policies.PermissionVaultLifecycle)
}

func recordSmallFirmRelaxed(ctx context.Context, firmID, docID, actorUserID, approvers int64) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "sod.small_firm_relaxed",
		SubjectType: "VaultDocument", SubjectID: &docID,
		Metadata: map[string]any{"rule": "document_approve", "approvers_count": approvers},
	})

	return err
}

func resolveTransitionReason(ctx context.Context, in TransitionInput) (*string, bool, error) {
	trimmed := trimOpt(in.Reason)
	if in.ToState == models.StateAssinado && !in.ViaSigningFlow {
		if trimmed == nil {
			return nil, false, httperr.Field("reason", "Informe uma justificativa registrando que o documento foi assinado fora da plataforma.")
		}
		enc, err := crypt.EncryptString(ctx, "assinado fora da plataforma: "+*trimmed)
		return &enc, true, err
	}
	if trimmed == nil {
		return nil, false, nil
	}
	enc, err := crypt.EncryptString(ctx, *trimmed)

	return &enc, false, err
}

func applyTransitionUpdate(ctx context.Context, firmID, docID, actorUserID int64, doc lockedLifecycleDoc, toState string, today date.Date, reasonEnc *string, outsideSigned bool) error {
	retentionEnds, isArchiving, err := transitionRetention(ctx, firmID, doc.Kind, doc.LegalCaseID, toState, today)
	if err != nil {
		return err
	}
	author := doc.DraftAuthorID
	if toState == models.StateRascunho && author == nil {
		author = &actorUserID
	}
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, updateTransitionSQL, toState, author, isArchiving, retentionEnds, now, firmID, docID); err != nil {
		return err
	}

	return logTransitionAndActivity(ctx, firmID, docID, actorUserID, doc.LifecycleState, toState, reasonEnc, outsideSigned)
}

const updateTransitionSQL = `UPDATE vault_documents SET lifecycle_state = ?, draft_author_id = ?,
	archived_at = CASE WHEN ? THEN COALESCE(archived_at, now()) ELSE archived_at END,
	retention_ends_on = ?, revision = revision + 1, updated_at = ?
	WHERE firm_id = ? AND id = ?`

func transitionRetention(ctx context.Context, firmID int64, kind string, caseID *int64, toState string, today date.Date) (*date.Date, bool, error) {
	if toState != models.StateArquivado && toState != models.StateRetencao {
		return nil, false, nil
	}
	ends, err := computeRetentionEndsOn(ctx, firmID, kind, caseID, today)

	return ends, true, err
}

func computeRetentionEndsOn(ctx context.Context, firmID int64, kind string, caseID *int64, today date.Date) (*date.Date, error) {
	years, err := retentionYearsForKind(ctx, firmID, kind)
	if err != nil {
		return nil, err
	}
	if caseID == nil {
		ends := stallperiods.AddYears(today, years)
		return &ends, nil
	}

	return caseRetentionEndsOn(ctx, firmID, *caseID, years)
}

type caseStatusDates struct {
	Status   string     `db:"status"`
	ClosedOn *date.Date `db:"closed_on"`
}

func caseRetentionEndsOn(ctx context.Context, firmID, caseID int64, policyYears int) (*date.Date, error) {
	row, err := db.SelectOne[caseStatusDates](ctx, "SELECT status, closed_on FROM legal_cases WHERE firm_id = ? AND id = ?", firmID, caseID)
	if errors.Is(err, sql.ErrNoRows) || row.ClosedOn == nil || (row.Status != "closed" && row.Status != "archived") {
		if errors.Is(err, sql.ErrNoRows) {
			return nil, nil
		}
		return nil, err
	}
	ends := stallperiods.AddYears(*row.ClosedOn, max(policyYears, retentionYears))

	return &ends, nil
}

func logTransitionAndActivity(ctx context.Context, firmID, docID, actorUserID int64, fromState, toState string, reasonEnc *string, outsideSigned bool) error {
	if _, err := db.Exec(ctx, `INSERT INTO vault_document_lifecycle_logs
		(firm_id, document_id, user_id, from_state, to_state, reason_encrypted, outside_platform_signed)
		VALUES (?, ?, ?, ?, ?, ?, ?)`, firmID, docID, actorUserID, fromState, toState, reasonEnc, outsideSigned); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "vault_document.lifecycle_transitioned",
		SubjectType: "VaultDocument", SubjectID: &docID,
		Metadata: map[string]any{"from_state": fromState, "to_state": toState},
	})

	return err
}

// ReabrirDocument moves an approved, signing, signed, or archived document back to rascunho.
func ReabrirDocument(ctx context.Context, firmID, docID, actorUserID, expectedRevision int64, reason string, signedJustification *string) (models.VaultDocument, error) {
	trimmed := strings.TrimSpace(reason)
	if trimmed == "" {
		return models.VaultDocument{}, httperr.Field("reason", "Informe o motivo para reabrir o documento.")
	}

	return db.TransactionValue(ctx, func(ctx context.Context) (models.VaultDocument, error) {
		return reabrirInTx(ctx, firmID, docID, actorUserID, expectedRevision, trimmed, trimOpt(signedJustification))
	})
}

func reabrirInTx(ctx context.Context, firmID, docID, actorUserID, expectedRevision int64, reason string, signedJust *string) (models.VaultDocument, error) {
	doc, err := lockForTransition(ctx, firmID, docID, expectedRevision)
	if err != nil {
		return models.VaultDocument{}, err
	}
	fullReason, err := reabrirReason(doc.LifecycleState, reason, signedJust)
	if err != nil {
		return models.VaultDocument{}, err
	}
	reasonEnc, err := crypt.EncryptString(ctx, fullReason)
	if err != nil {
		return models.VaultDocument{}, err
	}
	if err := writeReabrirUpdate(ctx, firmID, docID, actorUserID, doc.LifecycleState, reasonEnc); err != nil {
		return models.VaultDocument{}, err
	}

	return model.Query[models.VaultDocument]().WhereEq("firm_id", firmID).WhereEq("id", docID).First(ctx)
}

func reabrirReason(state, reason string, signedJust *string) (string, error) {
	switch state {
	case models.StateAssinado:
		if signedJust == nil {
			return "", httperr.Field("signed_justification", "Informe a justificativa específica para reabrir um documento já assinado.")
		}
		return "Reabertura de documento assinado: " + reason + " — Justificativa: " + *signedJust, nil
	case models.StateAprovado, models.StateEmAssinatura, models.StateArquivado:
		return "Reabertura: " + reason, nil
	default:
		return "", httperr.Field("lifecycle_state", "Apenas documentos aprovados, em assinatura, assinados ou arquivados podem ser reabertos.")
	}
}

func writeReabrirUpdate(ctx context.Context, firmID, docID, actorUserID int64, fromState, reasonEnc string) error {
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, `UPDATE vault_documents SET lifecycle_state = 'rascunho', draft_author_id = ?,
		retention_ends_on = NULL, revision = revision + 1, updated_at = ? WHERE firm_id = ? AND id = ?`,
		actorUserID, now, firmID, docID); err != nil {
		return err
	}
	if _, err := db.Exec(ctx, `INSERT INTO vault_document_lifecycle_logs
		(firm_id, document_id, user_id, from_state, to_state, reason_encrypted) VALUES (?, ?, ?, ?, 'rascunho', ?)`,
		firmID, docID, actorUserID, fromState, reasonEnc); err != nil {
		return err
	}

	return recordReopenActivity(ctx, firmID, docID, actorUserID, fromState)
}

func recordReopenActivity(ctx context.Context, firmID, docID, actorUserID int64, fromState string) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "vault_document.lifecycle_reopened",
		SubjectType: "VaultDocument", SubjectID: &docID,
		Metadata: map[string]any{"from_state": fromState, "to_state": models.StateRascunho},
	})

	return err
}

// VerifyIntegrity checks ciphertext decryption, size, and SHA-256 and records the result on non-disposed docs.
func VerifyIntegrity(ctx context.Context, firmID int64, doc *models.VaultDocument, actorUserID int64) (bool, error) {
	ok, err := VerifyObjectIntegrity(ctx, firmID, doc.ID, doc.Disk, doc.StoragePath, doc.DataKeyEncrypted, doc.SizeBytes, doc.Sha256)
	if err != nil {
		return false, err
	}
	if err := saveIntegrityStatus(ctx, firmID, doc, actorUserID, ok); err != nil {
		return false, err
	}

	return ok, nil
}

func saveIntegrityStatus(ctx context.Context, firmID int64, doc *models.VaultDocument, actorUserID int64, ok bool) error {
	status, action := "corrupted", "vault_document.integrity_failed"
	if ok {
		status, action = "ok", "vault_document.integrity_verified"
	}
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, `UPDATE vault_documents SET last_integrity_check_at = ?, last_integrity_status = ?, updated_at = ?
		WHERE firm_id = ? AND id = ? AND erased_at IS NULL AND lifecycle_state <> 'descartado'`,
		now, status, now, firmID, doc.ID); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: action, SubjectType: "VaultDocument", SubjectID: &doc.ID,
		Metadata: map[string]any{"version_number": doc.CurrentVersionNumber, "status": status},
	})

	return err
}

// SetLegalHold toggles legal_hold on a Vault document under FOR UPDATE with revision check.
func SetLegalHold(ctx context.Context, firmID, docID, actorUserID, expectedRevision int64, hold bool, reason *string) (models.VaultDocument, error) {
	trimmed := trimOpt(reason)
	if hold && trimmed == nil {
		return models.VaultDocument{}, httperr.Field("reason", "Informe o motivo da suspensão de descarte (legal hold).")
	}
	var reasonEnc *string
	if hold && trimmed != nil {
		enc, err := crypt.EncryptString(ctx, *trimmed)
		if err != nil {
			return models.VaultDocument{}, err
		}
		reasonEnc = &enc
	}

	return db.TransactionValue(ctx, func(ctx context.Context) (models.VaultDocument, error) {
		return legalHoldInTx(ctx, firmID, docID, actorUserID, expectedRevision, hold, reasonEnc)
	})
}

func legalHoldInTx(ctx context.Context, firmID, docID, actorUserID, expectedRevision int64, hold bool, reasonEnc *string) (models.VaultDocument, error) {
	doc, err := lockForHold(ctx, firmID, docID, expectedRevision)
	if err != nil {
		return models.VaultDocument{}, err
	}
	if doc.LifecycleState == models.StateDescartado {
		return models.VaultDocument{}, httperr.Field("legal_hold", "Documento já descartado.")
	}
	if err := writeLegalHold(ctx, firmID, docID, actorUserID, hold, reasonEnc); err != nil {
		return models.VaultDocument{}, err
	}

	return model.Query[models.VaultDocument]().WhereEq("firm_id", firmID).WhereEq("id", docID).First(ctx)
}

func lockForHold(ctx context.Context, firmID, docID, expectedRevision int64) (lockedLifecycleDoc, error) {
	doc, err := db.SelectOne[lockedLifecycleDoc](ctx, `SELECT lifecycle_state, revision FROM vault_documents
		WHERE firm_id = ? AND id = ? AND deleted_at IS NULL AND erased_at IS NULL FOR UPDATE`, firmID, docID)
	if errors.Is(err, sql.ErrNoRows) {
		return lockedLifecycleDoc{}, httperr.NotFound()
	}
	if err != nil {
		return lockedLifecycleDoc{}, err
	}
	if doc.Revision != expectedRevision {
		return lockedLifecycleDoc{}, &web.Error{Status: http.StatusConflict, Message: "Este documento foi atualizado em outra aba. Recarregue a página antes de alterar a retenção."}
	}

	return doc, nil
}

func writeLegalHold(ctx context.Context, firmID, docID, actorUserID int64, hold bool, reasonEnc *string) error {
	now := date.Now(ctx).UTC()
	byID, holdAt := holdStamp(hold, actorUserID, now)
	if _, err := db.Exec(ctx, `UPDATE vault_documents SET legal_hold = ?, legal_hold_reason_encrypted = ?,
		legal_hold_by_id = ?, legal_hold_at = ?, revision = revision + 1, updated_at = ? WHERE firm_id = ? AND id = ?`,
		hold, reasonEnc, byID, holdAt, now, firmID, docID); err != nil {
		return err
	}

	return recordLegalHoldActivity(ctx, firmID, docID, actorUserID, hold)
}

func holdStamp(hold bool, actorUserID int64, now time.Time) (*int64, *time.Time) {
	if !hold {
		return nil, nil
	}

	return &actorUserID, &now
}

func recordLegalHoldActivity(ctx context.Context, firmID, docID, actorUserID int64, hold bool) error {
	action := "vault_document.legal_hold_released"
	if hold {
		action = "vault_document.legal_hold_set"
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: action, SubjectType: "VaultDocument", SubjectID: &docID,
		Metadata: map[string]any{"legal_hold": hold},
	})

	return err
}

func trimOpt(raw *string) *string {
	if raw == nil {
		return nil
	}
	trimmed := strings.TrimSpace(*raw)
	if trimmed == "" {
		return nil
	}

	return &trimmed
}
