package doctemplates

import (
	"context"
	"database/sql"
	"errors"
	"net/http"
	"slices"
	"strings"

	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// StaleMessage is returned with HTTP 409 when a clause or template revision is stale.
const StaleMessage = "Este modelo foi atualizado em outra aba. Recarregue a página antes de continuar."

// ClauseInput holds the content of one clause version.
type ClauseInput struct {
	Category   string
	Title      string
	Tags       string
	AppliesTo  *string
	Body       string
	ChangeNote *string
}

// PinnedRef pins a clause reference in a template version to a specific clause version.
type PinnedRef struct {
	ClauseID        int64 `json:"clause_id"`
	ClauseVersionID int64 `json:"clause_version_id"`
}

func checkClauseInput(in ClauseInput) error {
	if !slices.Contains(models.ClauseCategories, in.Category) {
		return httperr.Field("category", "Selecione uma categoria de cláusula válida.")
	}
	title := strings.TrimSpace(in.Title)
	if title == "" || len([]rune(title)) > 200 {
		return httperr.Field("title", "Informe um título com até 200 caracteres.")
	}
	if len([]rune(in.Tags)) > 300 {
		return httperr.Field("tags", "As etiquetas podem ter até 300 caracteres.")
	}

	return checkClauseAppliesAndBody(in)
}

func checkClauseAppliesAndBody(in ClauseInput) error {
	if in.AppliesTo != nil && len([]rune(*in.AppliesTo)) > 120 {
		return httperr.Field("applies_to", "A área de aplicação pode ter até 120 caracteres.")
	}
	if _, err := Parse(in.Body, ContextClause); err != nil {
		return httperr.Field("body", err.Error())
	}

	return nil
}

func checkChangeNote(note *string) error {
	if note != nil && len([]rune(*note)) > 500 {
		return httperr.Field("change_note", "A nota de alteração pode ter até 500 caracteres.")
	}

	return nil
}

// CreateClause creates a clause with its first immutable version.
func CreateClause(ctx context.Context, firmID, actorID int64, in ClauseInput) (int64, error) {
	if err := validateClauseAndNote(in); err != nil {
		return 0, err
	}
	title := strings.TrimSpace(in.Title)
	clauseID, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return insertClauseAndV1(ctx, firmID, actorID, title, in)
	})
	if err != nil {
		return 0, err
	}
	auditTemplateEvent(ctx, firmID, actorID, "modelos.clausula.criada", "document_clause", clauseID, nil)

	return clauseID, nil
}

func validateClauseAndNote(in ClauseInput) error {
	if err := checkClauseInput(in); err != nil {
		return err
	}

	return checkChangeNote(in.ChangeNote)
}

func insertClauseAndV1(ctx context.Context, firmID, actorID int64, title string, in ClauseInput) (int64, error) {
	clauseID, err := db.SelectOne[int64](ctx, `INSERT INTO document_clauses
		(firm_id, category, title, tags, applies_to, active, revision, created_by_id)
		VALUES (?, ?, ?, ?, ?, TRUE, 1, ?) RETURNING id`,
		firmID, in.Category, title, in.Tags, in.AppliesTo, actorID)
	if err != nil {
		return 0, err
	}
	verID, err := insertClauseVersion(ctx, firmID, clauseID, 1, in, title, actorID)
	if err != nil {
		return 0, err
	}
	_, err = db.Exec(ctx, "UPDATE document_clauses SET current_version_id = ? WHERE firm_id = ? AND id = ?", verID, firmID, clauseID)

	return clauseID, err
}

// NewClauseVersion appends an immutable version to a clause if expectedRevision matches.
func NewClauseVersion(ctx context.Context, firmID, actorID, clauseID, expectedRevision int64, in ClauseInput) (int64, error) {
	if err := validateClauseAndNote(in); err != nil {
		return 0, err
	}
	title := strings.TrimSpace(in.Title)
	verID, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return appendClauseVersionTx(ctx, firmID, actorID, clauseID, expectedRevision, title, in)
	})
	if err != nil {
		return 0, err
	}
	auditTemplateEvent(ctx, firmID, actorID, "modelos.clausula.versao", "document_clause", clauseID, map[string]any{"version_id": verID})

	return verID, nil
}

func appendClauseVersionTx(ctx context.Context, firmID, actorID, clauseID, expectedRevision int64, title string, in ClauseInput) (int64, error) {
	if err := lockClauseRevision(ctx, firmID, clauseID, expectedRevision); err != nil {
		return 0, err
	}
	num, err := db.SelectOne[int32](ctx, "SELECT COALESCE(MAX(version_number), 0) + 1 FROM document_clause_versions WHERE clause_id = ?", clauseID)
	if err != nil {
		return 0, err
	}
	verID, err := insertClauseVersion(ctx, firmID, clauseID, num, in, title, actorID)
	if err != nil {
		return 0, err
	}

	return verID, updateClauseHeader(ctx, firmID, clauseID, verID, title, in)
}

func updateClauseHeader(ctx context.Context, firmID, clauseID, verID int64, title string, in ClauseInput) error {
	_, err := db.Exec(ctx, `UPDATE document_clauses
		SET category = ?, title = ?, tags = ?, applies_to = ?, current_version_id = ?, revision = revision + 1, updated_at = now()
		WHERE firm_id = ? AND id = ?`,
		in.Category, title, in.Tags, in.AppliesTo, verID, firmID, clauseID)

	return err
}

// SetClauseActive toggles a clause's active flag if expectedRevision matches.
func SetClauseActive(ctx context.Context, firmID, actorID, clauseID, expectedRevision int64, active bool) error {
	if err := db.Transaction(ctx, func(ctx context.Context) error {
		return toggleClauseActiveTx(ctx, firmID, clauseID, expectedRevision, active)
	}); err != nil {
		return err
	}
	action := "modelos.clausula.desativada"
	if active {
		action = "modelos.clausula.ativada"
	}
	auditTemplateEvent(ctx, firmID, actorID, action, "document_clause", clauseID, nil)

	return nil
}

func toggleClauseActiveTx(ctx context.Context, firmID, clauseID, expectedRevision int64, active bool) error {
	if err := lockClauseRevision(ctx, firmID, clauseID, expectedRevision); err != nil {
		return err
	}
	_, err := db.Exec(ctx, "UPDATE document_clauses SET active = ?, revision = revision + 1, updated_at = now() WHERE firm_id = ? AND id = ?",
		active, firmID, clauseID)

	return err
}

type pinnedClauseRow struct {
	CurrentVersionID *int64 `db:"current_version_id"`
	Active           bool   `db:"active"`
}

// PinClauses resolves every {{clausula:<id>}} reference in source to its active current version.
func PinClauses(ctx context.Context, firmID int64, source string) ([]PinnedRef, error) {
	parsed, err := Parse(source, ContextTemplate)
	if err != nil {
		return nil, httperr.Field("source", err.Error())
	}

	return resolveUniqueClausePins(ctx, firmID, parsed.ClauseRefs)
}

func resolveUniqueClausePins(ctx context.Context, firmID int64, refs []int64) ([]PinnedRef, error) {
	pins := make([]PinnedRef, 0, len(refs))
	seen := make(map[int64]struct{}, len(refs))
	for _, clauseID := range refs {
		if _, ok := seen[clauseID]; ok {
			continue
		}
		seen[clauseID] = struct{}{}
		pin, err := pinOneClause(ctx, firmID, clauseID)
		if err != nil {
			return nil, err
		}
		pins = append(pins, pin)
	}

	return pins, nil
}

func pinOneClause(ctx context.Context, firmID, clauseID int64) (PinnedRef, error) {
	row, err := db.SelectOne[pinnedClauseRow](ctx,
		"SELECT current_version_id, active FROM document_clauses WHERE firm_id = ? AND id = ?",
		firmID, clauseID)
	if errors.Is(err, sql.ErrNoRows) {
		return PinnedRef{}, httperr.Field("source", "Uma cláusula referenciada não existe.")
	}
	if err != nil {
		return PinnedRef{}, err
	}
	if !row.Active {
		return PinnedRef{}, httperr.Field("source", "Uma cláusula referenciada está inativa.")
	}
	if row.CurrentVersionID == nil {
		return PinnedRef{}, httperr.Field("source", "Uma cláusula referenciada não tem versão.")
	}

	return PinnedRef{ClauseID: clauseID, ClauseVersionID: *row.CurrentVersionID}, nil
}

func insertClauseVersion(ctx context.Context, firmID, clauseID int64, number int32, in ClauseInput, title string, actorID int64) (int64, error) {
	return db.SelectOne[int64](ctx, `INSERT INTO document_clause_versions
		(firm_id, clause_id, version_number, category, title, tags, applies_to, body, change_note, created_by_id)
		VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id`,
		firmID, clauseID, number, in.Category, title, in.Tags, in.AppliesTo, in.Body, in.ChangeNote, actorID)
}

func lockClauseRevision(ctx context.Context, firmID, clauseID, expectedRevision int64) error {
	rev, err := db.SelectOne[int64](ctx,
		"SELECT revision FROM document_clauses WHERE firm_id = ? AND id = ? FOR UPDATE",
		firmID, clauseID)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}
	if err != nil {
		return err
	}
	if rev != expectedRevision {
		return &web.Error{Status: http.StatusConflict, Message: StaleMessage}
	}

	return nil
}

// FindClause loads a firm's clause or returns 404.
func FindClause(ctx context.Context, firmID, clauseID int64) (models.DocumentClause, error) {
	clause, err := model.Query[models.DocumentClause]().WhereEq("firm_id", firmID).WhereEq("id", clauseID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.DocumentClause{}, httperr.NotFound()
	}

	return clause, err
}
