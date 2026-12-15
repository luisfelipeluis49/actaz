package vault

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"slices"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// RetentionPolicyRow is a firm's retention rule for one Vault document kind.
type RetentionPolicyRow struct {
	DocumentKind    string `json:"document_kind"`
	RetentionYears  int32  `json:"retention_years"`
	LegalFloorYears int32  `json:"legal_floor_years"`
}

// DueDocumentItem is a Vault document whose retention period has expired.
type DueDocumentItem struct {
	ID               int64     `json:"id"`
	Title            string    `json:"title"`
	Kind             string    `json:"kind"`
	LifecycleState   string    `json:"lifecycle_state"`
	Sha256           string    `json:"sha256"`
	RetentionEndsOn  date.Date `json:"retention_ends_on"`
	LegalHold        bool      `json:"legal_hold"`
	LegalCaseID      *int64    `json:"legal_case_id"`
	BlockedReason    *string   `json:"blocked_reason"`
	PendingRequestID *int64    `json:"pending_request_id"`
}

// DefaultPolicyForKind returns the default retention years and legal floor for kind.
func DefaultPolicyForKind(kind string) (int32, int32) {
	if kind == "other" {
		return 5, 1
	}

	return 5, 5
}

// FirmPolicies lists retention policies for every document kind in the firm.
func FirmPolicies(ctx context.Context, firmID int64) ([]RetentionPolicyRow, error) {
	stored, err := model.Query[models.VaultRetentionPolicy]().WhereEq("firm_id", firmID).Get(ctx)
	if err != nil {
		return nil, err
	}
	byKind := make(map[string]models.VaultRetentionPolicy, len(stored))
	for _, s := range stored {
		byKind[s.DocumentKind] = s
	}

	return buildPolicyRows(byKind), nil
}

func buildPolicyRows(byKind map[string]models.VaultRetentionPolicy) []RetentionPolicyRow {
	out := make([]RetentionPolicyRow, 0, len(models.DocumentKinds))
	for _, kind := range models.DocumentKinds {
		if row, ok := byKind[kind]; ok {
			out = append(out, RetentionPolicyRow{DocumentKind: row.DocumentKind, RetentionYears: row.RetentionYears, LegalFloorYears: row.LegalFloorYears})
			continue
		}
		def, floor := DefaultPolicyForKind(kind)
		out = append(out, RetentionPolicyRow{DocumentKind: kind, RetentionYears: def, LegalFloorYears: floor})
	}

	return out
}

// UpsertRetentionPolicy sets the retention period for kind respecting the statutory floor.
func UpsertRetentionPolicy(ctx context.Context, firmID, actorUserID int64, kind string, years int32) error {
	if !validKind(kind) {
		return httperr.Field("document_kind", "Categoria de documento inválida.")
	}
	_, floor := DefaultPolicyForKind(kind)
	if years < floor {
		return httperr.Field("retention_years", fmt.Sprintf("O prazo mínimo legal para esta categoria é de %d ano(s).", floor))
	}
	if years > 100 {
		return httperr.Field("retention_years", "Informe um prazo de até 100 anos.")
	}

	return saveRetentionPolicy(ctx, firmID, actorUserID, kind, years, floor)
}

func saveRetentionPolicy(ctx context.Context, firmID, actorUserID int64, kind string, years, floor int32) error {
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, `INSERT INTO vault_retention_policies
		(firm_id, document_kind, retention_years, legal_floor_years, updated_by_id, created_at, updated_at)
		VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT (firm_id, document_kind) DO UPDATE SET
		retention_years = EXCLUDED.retention_years, updated_by_id = EXCLUDED.updated_by_id, updated_at = EXCLUDED.updated_at`,
		firmID, kind, years, floor, actorUserID, now, now); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "vault_retention_policy.updated",
		SubjectType: "VaultRetentionPolicy", Metadata: map[string]any{"document_kind": kind, "retention_years": years},
	})

	return err
}

// ListDueDocuments lists non-erased Vault documents past their retention date, redacting inaccessible titles.
func ListDueDocuments(ctx context.Context, firmID, userID int64, today date.Date) ([]DueDocumentItem, error) {
	ctx, err := ensureViewerContext(ctx, firmID, userID)
	if err != nil {
		return nil, err
	}
	docs, err := model.Query[models.VaultDocument]().
		WhereEq("firm_id", firmID).WhereNull("erased_at").WhereNotNull("retention_ends_on").
		WhereLt("retention_ends_on", today).WhereIn("lifecycle_state", []string{models.StateArquivado, models.StateRetencao}).
		OrderBy("retention_ends_on").OrderBy("id").Get(ctx)
	if err != nil {
		return nil, err
	}

	return buildDueItems(ctx, firmID, docs, today)
}

func ensureViewerContext(ctx context.Context, firmID, userID int64) (context.Context, error) {
	if existing := tenancy.From(ctx); existing != nil && existing.Membership.UserID == userID && existing.Firm.ID == firmID {
		return ctx, nil
	}
	member, err := tenancy.Resolve(ctx, userID, firmID)
	if err != nil || member == nil {
		return ctx, err
	}

	return tenancy.With(ctx, member), nil
}

func buildDueItems(ctx context.Context, firmID int64, docs []models.VaultDocument, today date.Date) ([]DueDocumentItem, error) {
	out := make([]DueDocumentItem, 0, len(docs))
	for i := range docs {
		item, err := dueItemForDoc(ctx, firmID, &docs[i], today)
		if err != nil {
			return nil, err
		}
		out = append(out, item)
	}

	return out, nil
}

func dueItemForDoc(ctx context.Context, firmID int64, doc *models.VaultDocument, today date.Date) (DueDocumentItem, error) {
	title, err := visibleTitleOrRedacted(ctx, doc)
	if err != nil {
		return DueDocumentItem{}, err
	}
	blocker, err := disposalBlocker(ctx, firmID, doc, today)
	if err != nil {
		return DueDocumentItem{}, err
	}
	pendingID, err := pendingRequestForDoc(ctx, firmID, doc.ID)

	return DueDocumentItem{
		ID: doc.ID, Title: title, Kind: doc.Kind, LifecycleState: doc.LifecycleState,
		Sha256: doc.Sha256, RetentionEndsOn: *doc.RetentionEndsOn, LegalHold: doc.LegalHold,
		LegalCaseID: doc.LegalCaseID, BlockedReason: blocker, PendingRequestID: pendingID,
	}, err
}

func visibleTitleOrRedacted(ctx context.Context, doc *models.VaultDocument) (string, error) {
	visible, err := IsVisibleTo(ctx, doc)
	if err != nil {
		return "", err
	}
	if !visible {
		return fmt.Sprintf("Documento restrito #%d", doc.ID), nil
	}
	title, err := Title(ctx, doc)
	if err != nil {
		return fmt.Sprintf("Documento #%d", doc.ID), nil
	}

	return title, nil
}

func pendingRequestForDoc(ctx context.Context, firmID, docID int64) (*int64, error) {
	id, err := db.SelectOne[int64](ctx, `SELECT r.id FROM vault_disposal_request_items i
		JOIN vault_disposal_requests r ON r.firm_id = i.firm_id AND r.id = i.disposal_request_id
		WHERE i.firm_id = ? AND i.document_id = ? AND r.status = 'pending' LIMIT 1`, firmID, docID)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &id, err
}

func disposalBlocker(ctx context.Context, firmID int64, doc *models.VaultDocument, today date.Date) (*string, error) {
	if msg := docBlockerReason(doc, today); msg != nil {
		return msg, nil
	}
	if doc.LegalCaseID != nil {
		if msg, err := caseDisposalBlocker(ctx, firmID, *doc.LegalCaseID); err != nil || msg != nil {
			return msg, err
		}
	}
	if doc.ContactID != nil {
		return contactDisposalBlocker(ctx, firmID, *doc.ContactID)
	}

	return nil, nil
}

func docBlockerReason(doc *models.VaultDocument, today date.Date) *string {
	switch {
	case doc.LegalHold:
		return ptrStr("Documento sob bloqueio legal (legal hold).")
	case doc.RetentionObligation:
		return ptrStr("Documento marcado com obrigação de retenção.")
	case doc.RetentionEndsOn == nil:
		return ptrStr("Prazo de retenção ainda não iniciado ou processo ativo.")
	case !doc.RetentionEndsOn.Before(today):
		return ptrStr("Prazo de retenção ainda em curso.")
	default:
		return nil
	}
}

func caseDisposalBlocker(ctx context.Context, firmID, caseID int64) (*string, error) {
	row, err := db.SelectOne[caseStatusDates](ctx, "SELECT status, closed_on FROM legal_cases WHERE firm_id = ? AND id = ?", firmID, caseID)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return nil, err
	}
	if errors.Is(err, sql.ErrNoRows) || row.ClosedOn == nil || (row.Status != "closed" && row.Status != "archived") {
		return ptrStr("Processo vinculado ainda está ativo ou sem arquivamento definitivo."), nil
	}

	return nil, nil
}

func contactDisposalBlocker(ctx context.Context, firmID, contactID int64) (*string, error) {
	open, err := db.SelectOne[bool](ctx, `SELECT EXISTS(SELECT 1 FROM data_subject_requests
		WHERE firm_id = ? AND contact_id = ? AND request_type IN ('eliminacao', 'anonimizacao_bloqueio_eliminacao')
		AND status NOT IN ('atendida', 'negada', 'cancelada'))`, firmID, contactID)
	if err == nil && open {
		return ptrStr("Existe solicitação de eliminação LGPD (#76) em aberto para o titular; conclua o fluxo LGPD primeiro."), nil
	}

	return nil, err
}

// RequestDisposal creates a pending two-person disposal request for eligible documents.
func RequestDisposal(ctx context.Context, firmID, actorUserID int64, docIDs []int64, reason string) (int64, error) {
	trimmed := trimOpt(&reason)
	if trimmed == nil {
		return 0, httperr.Field("reason", "Informe a justificativa para a eliminação.")
	}
	uniqueIDs := uniqueSortedIDs(docIDs)
	if len(uniqueIDs) == 0 {
		return 0, httperr.Field("document_ids", "Selecione ao menos um documento para eliminação.")
	}
	reasonEnc, err := crypt.EncryptString(ctx, *trimmed)
	if err != nil {
		return 0, err
	}
	today := date.Of(date.Now(ctx).In(zone.Location))

	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return requestDisposalInTx(ctx, firmID, actorUserID, uniqueIDs, reasonEnc, today)
	})
}

func requestDisposalInTx(ctx context.Context, firmID, actorUserID int64, docIDs []int64, reasonEnc string, today date.Date) (int64, error) {
	docs, err := lockEligibleDisposalDocs(ctx, firmID, docIDs, today)
	if err != nil {
		return 0, err
	}
	reqID, err := db.SelectOne[int64](ctx, `INSERT INTO vault_disposal_requests (firm_id, requested_by_id, reason_encrypted, status)
		VALUES (?, ?, ?, 'pending') RETURNING id`, firmID, actorUserID, reasonEnc)
	if err != nil {
		return 0, err
	}
	if err := insertDisposalItems(ctx, firmID, reqID, docs); err != nil {
		return 0, err
	}

	return reqID, recordDisposalRequestActivity(ctx, firmID, actorUserID, reqID, len(docs))
}

func recordDisposalRequestActivity(ctx context.Context, firmID, actorUserID, reqID int64, count int) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "vault_document.disposal_requested",
		SubjectType: "VaultDisposalRequest", SubjectID: &reqID, Metadata: map[string]any{"document_count": count},
	})

	return err
}

func lockEligibleDisposalDocs(ctx context.Context, firmID int64, docIDs []int64, today date.Date) ([]models.VaultDocument, error) {
	docs := make([]models.VaultDocument, 0, len(docIDs))
	for _, docID := range docIDs {
		doc, err := lockOneDisposalDoc(ctx, firmID, docID, today)
		if err != nil {
			return nil, err
		}
		docs = append(docs, doc)
	}

	return docs, nil
}

func lockOneDisposalDoc(ctx context.Context, firmID, docID int64, today date.Date) (models.VaultDocument, error) {
	doc, err := model.Query[models.VaultDocument]().WhereEq("firm_id", firmID).WhereEq("id", docID).WhereNull("erased_at").LockForUpdate().First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.VaultDocument{}, httperr.NotFound()
	}
	if err != nil {
		return models.VaultDocument{}, err
	}
	if err := checkDisposalEligibility(ctx, firmID, &doc, today); err != nil {
		return models.VaultDocument{}, err
	}

	return doc, nil
}

func checkDisposalEligibility(ctx context.Context, firmID int64, doc *models.VaultDocument, today date.Date) error {
	if doc.LifecycleState != models.StateArquivado && doc.LifecycleState != models.StateRetencao {
		return httperr.Field("document_ids", "Apenas documentos arquivados ou em retenção podem entrar em eliminação.")
	}
	if blocker, err := disposalBlocker(ctx, firmID, doc, today); err != nil || blocker != nil {
		if err != nil {
			return err
		}
		return httperr.Field("document_ids", *blocker)
	}
	if pending, err := pendingRequestForDoc(ctx, firmID, doc.ID); err != nil || pending != nil {
		if err != nil {
			return err
		}
		return httperr.Field("document_ids", "Já existe solicitação de eliminação pendente para um dos documentos selecionados.")
	}

	return nil
}

func insertDisposalItems(ctx context.Context, firmID, reqID int64, docs []models.VaultDocument) error {
	for _, doc := range docs {
		if _, err := db.Exec(ctx, `INSERT INTO vault_disposal_request_items (firm_id, disposal_request_id, document_id, sha256)
			VALUES (?, ?, ?, ?)`, firmID, reqID, doc.ID, doc.Sha256); err != nil {
			return err
		}
	}

	return nil
}

func uniqueSortedIDs(ids []int64) []int64 {
	if len(ids) == 0 {
		return nil
	}
	out := slices.Clone(ids)
	slices.Sort(out)

	return slices.Compact(out)
}

func ptrStr(s string) *string { return &s }
