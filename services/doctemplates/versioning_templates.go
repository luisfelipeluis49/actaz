package doctemplates

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"net/http"
	"slices"
	"sort"
	"strings"

	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// TemplateInput holds the header and source of one template version.
type TemplateInput struct {
	Name         string
	DocumentType string
	Restricted   bool
	Source       string
	ChangeNote   *string
}

// CreateTemplate creates a template with its first (unpublished) version.
func CreateTemplate(ctx context.Context, firmID, actorID int64, in TemplateInput) (int64, error) {
	pins, required, err := prepareTemplateVersionInputs(ctx, firmID, in)
	if err != nil {
		return 0, err
	}
	templateID, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return insertTemplateAndV1(ctx, firmID, actorID, in, pins, required)
	})
	if err != nil {
		return 0, err
	}
	auditTemplateEvent(ctx, firmID, actorID, "modelos.criado", "document_template", templateID, nil)

	return templateID, nil
}

func insertTemplateAndV1(ctx context.Context, firmID, actorID int64, in TemplateInput, pins []PinnedRef, required []string) (int64, error) {
	templateID, err := db.SelectOne[int64](ctx, `INSERT INTO document_templates
		(firm_id, name, document_type, restricted, revision, created_by_id)
		VALUES (?, ?, ?, ?, 1, ?) RETURNING id`,
		firmID, strings.TrimSpace(in.Name), in.DocumentType, in.Restricted, actorID)
	if err != nil {
		return 0, err
	}
	_, err = insertTemplateVersion(ctx, firmID, templateID, 1, actorID, in, pins, required)

	return templateID, err
}

// NewTemplateVersion appends an immutable unpublished version to an existing template.
func NewTemplateVersion(ctx context.Context, firmID, actorID, templateID, expectedRevision int64, in TemplateInput) (int64, error) {
	pins, required, err := prepareTemplateVersionInputs(ctx, firmID, in)
	if err != nil {
		return 0, err
	}
	verID, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return appendTemplateVersionTx(ctx, firmID, actorID, templateID, expectedRevision, in, pins, required)
	})
	if err != nil {
		return 0, err
	}
	auditTemplateEvent(ctx, firmID, actorID, "modelos.versao", "document_template", templateID, map[string]any{"version_id": verID})

	return verID, nil
}

func appendTemplateVersionTx(ctx context.Context, firmID, actorID, templateID, expectedRevision int64, in TemplateInput, pins []PinnedRef, required []string) (int64, error) {
	if _, err := lockTemplate(ctx, firmID, templateID, expectedRevision); err != nil {
		return 0, err
	}
	num, err := db.SelectOne[int32](ctx, "SELECT COALESCE(MAX(version_number), 0) + 1 FROM document_template_versions WHERE template_id = ?", templateID)
	if err != nil {
		return 0, err
	}
	verID, err := insertTemplateVersion(ctx, firmID, templateID, num, actorID, in, pins, required)
	if err != nil {
		return 0, err
	}
	_, err = db.Exec(ctx, `UPDATE document_templates
		SET name = ?, document_type = ?, restricted = ?, revision = revision + 1, updated_at = now()
		WHERE firm_id = ? AND id = ?`,
		strings.TrimSpace(in.Name), in.DocumentType, in.Restricted, firmID, templateID)

	return verID, err
}

func prepareTemplateVersionInputs(ctx context.Context, firmID int64, in TemplateInput) ([]PinnedRef, []string, error) {
	if err := checkTemplateHeader(in); err != nil {
		return nil, nil, err
	}
	pins, err := PinClauses(ctx, firmID, in.Source)
	if err != nil {
		return nil, nil, err
	}
	required, err := RequiredFields(ctx, firmID, in.Source, pins)

	return pins, required, err
}

// Publish publishes one version of a template.
func Publish(ctx context.Context, firmID, actorID, templateID, expectedRevision, versionID int64) error {
	err := db.Transaction(ctx, func(ctx context.Context) error {
		return publishTx(ctx, firmID, actorID, templateID, expectedRevision, versionID)
	})
	if err != nil {
		return err
	}
	auditTemplateEvent(ctx, firmID, actorID, "modelos.publicado", "document_template", templateID, map[string]any{"version_id": versionID})

	return nil
}

func publishTx(ctx context.Context, firmID, actorID, templateID, expectedRevision, versionID int64) error {
	locked, err := lockTemplate(ctx, firmID, templateID, expectedRevision)
	if err != nil {
		return err
	}
	if locked.PublishedVersionID != nil && *locked.PublishedVersionID == versionID {
		return httperr.Field("version_id", "Esta versão já está publicada.")
	}
	if err := validateVersionPinsForPublish(ctx, firmID, templateID, versionID); err != nil {
		return err
	}

	return recordPublication(ctx, firmID, actorID, templateID, versionID, models.PublicationPublished, &versionID)
}

func validateVersionPinsForPublish(ctx context.Context, firmID, templateID, versionID int64) error {
	clauseRefs, err := db.SelectOne[string](ctx,
		"SELECT clause_refs FROM document_template_versions WHERE firm_id = ? AND template_id = ? AND id = ?",
		firmID, templateID, versionID)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}
	if err != nil {
		return err
	}

	return checkAllPinnedClauses(ctx, firmID, clauseRefs)
}

func checkAllPinnedClauses(ctx context.Context, firmID int64, clauseRefs string) error {
	var pins []PinnedRef
	if err := json.Unmarshal([]byte(clauseRefs), &pins); err != nil {
		return err
	}
	for _, pin := range pins {
		if err := verifyPinnedClauseForPublish(ctx, firmID, pin); err != nil {
			return err
		}
	}

	return nil
}

func verifyPinnedClauseForPublish(ctx context.Context, firmID int64, pin PinnedRef) error {
	row, err := db.SelectOne[pinnedClauseRow](ctx,
		"SELECT current_version_id, active FROM document_clauses WHERE firm_id = ? AND id = ?",
		firmID, pin.ClauseID)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.Field("source", "Uma cláusula referenciada não existe mais.")
	}
	if err != nil {
		return err
	}
	if !row.Active {
		return httperr.Field("source", "Uma cláusula referenciada está inativa.")
	}
	if row.CurrentVersionID == nil || *row.CurrentVersionID != pin.ClauseVersionID {
		return httperr.Field("source", "Uma cláusula foi alterada depois deste modelo. Crie uma nova versão do modelo antes de publicar.")
	}

	return nil
}

// Unpublish clears the published version pointer while preserving publication history.
func Unpublish(ctx context.Context, firmID, actorID, templateID, expectedRevision int64) error {
	previous, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return unpublishTx(ctx, firmID, actorID, templateID, expectedRevision)
	})
	if err != nil {
		return err
	}
	auditTemplateEvent(ctx, firmID, actorID, "modelos.despublicado", "document_template", templateID, map[string]any{"version_id": previous})

	return nil
}

func unpublishTx(ctx context.Context, firmID, actorID, templateID, expectedRevision int64) (int64, error) {
	locked, err := lockTemplate(ctx, firmID, templateID, expectedRevision)
	if err != nil {
		return 0, err
	}
	if locked.PublishedVersionID == nil {
		return 0, httperr.Field("template_id", "Este modelo não tem versão publicada.")
	}
	prev := *locked.PublishedVersionID

	return prev, recordPublication(ctx, firmID, actorID, templateID, prev, models.PublicationUnpublished, nil)
}

func recordPublication(ctx context.Context, firmID, actorID, templateID, historyVerID int64, action string, publishedVerID *int64) error {
	_, err := db.Exec(ctx, "UPDATE document_templates SET published_version_id = ?, revision = revision + 1, updated_at = now() WHERE firm_id = ? AND id = ?",
		publishedVerID, firmID, templateID)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, "INSERT INTO document_template_publications (firm_id, template_id, version_id, action, actor_user_id) VALUES (?, ?, ?, ?, ?)",
		firmID, templateID, historyVerID, action, actorID)

	return err
}

// RequiredFields returns the sorted list of merge fields used by source and its pinned clauses.
func RequiredFields(ctx context.Context, firmID int64, source string, pins []PinnedRef) ([]string, error) {
	parsed, err := Parse(source, ContextTemplate)
	if err != nil {
		return nil, httperr.Field("source", err.Error())
	}
	fields := parsed.Fields
	for _, pin := range pins {
		if err := collectClauseFields(ctx, firmID, pin.ClauseVersionID, fields); err != nil {
			return nil, err
		}
	}
	out := make([]string, 0, len(fields))
	for f := range fields {
		out = append(out, f)
	}
	sort.Strings(out)

	return out, nil
}

func collectClauseFields(ctx context.Context, firmID, versionID int64, fields map[string]struct{}) error {
	body, err := db.SelectOne[string](ctx,
		"SELECT body FROM document_clause_versions WHERE firm_id = ? AND id = ?",
		firmID, versionID)
	if errors.Is(err, sql.ErrNoRows) {
		return nil
	}
	if err != nil {
		return err
	}
	parsed, err := Parse(body, ContextClause)
	if err != nil {
		return httperr.Field("source", err.Error())
	}
	for f := range parsed.Fields {
		fields[f] = struct{}{}
	}

	return nil
}

func checkTemplateHeader(in TemplateInput) error {
	name := strings.TrimSpace(in.Name)
	if name == "" || len([]rune(name)) > 200 {
		return httperr.Field("name", "Informe um nome com até 200 caracteres.")
	}
	if !slices.Contains(models.DocumentKinds, in.DocumentType) {
		return httperr.Field("document_type", "Selecione um tipo de documento válido.")
	}
	if err := checkChangeNote(in.ChangeNote); err != nil {
		return err
	}
	if _, err := Parse(in.Source, ContextTemplate); err != nil {
		return httperr.Field("source", err.Error())
	}

	return nil
}

func insertTemplateVersion(ctx context.Context, firmID, templateID int64, number int32, actorID int64, in TemplateInput, pins []PinnedRef, required []string) (int64, error) {
	reqJSON, err := json.Marshal(required)
	if err != nil {
		return 0, err
	}
	pinsJSON, err := json.Marshal(pins)
	if err != nil {
		return 0, err
	}

	return db.SelectOne[int64](ctx, `INSERT INTO document_template_versions
		(firm_id, template_id, version_number, source, required_fields, clause_refs, change_note, created_by_id)
		VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id`,
		firmID, templateID, number, in.Source, string(reqJSON), string(pinsJSON), in.ChangeNote, actorID)
}

type lockedTemplateRow struct {
	Revision           int64  `db:"revision"`
	PublishedVersionID *int64 `db:"published_version_id"`
}

func lockTemplate(ctx context.Context, firmID, templateID, expectedRevision int64) (lockedTemplateRow, error) {
	row, err := db.SelectOne[lockedTemplateRow](ctx,
		"SELECT revision, published_version_id FROM document_templates WHERE firm_id = ? AND id = ? FOR UPDATE",
		firmID, templateID)
	if errors.Is(err, sql.ErrNoRows) {
		return lockedTemplateRow{}, httperr.NotFound()
	}
	if err != nil {
		return lockedTemplateRow{}, err
	}
	if row.Revision != expectedRevision {
		return lockedTemplateRow{}, &web.Error{Status: http.StatusConflict, Message: StaleMessage}
	}

	return row, nil
}

func auditTemplateEvent(ctx context.Context, firmID, actorID int64, action, subject string, subjectID int64, meta map[string]any) {
	_, _ = models.RecordActivity(ctx, models.Activity{
		FirmID:      &firmID,
		UserID:      &actorID,
		Action:      action,
		SubjectType: subject,
		SubjectID:   &subjectID,
		Metadata:    meta,
	})
}

// FindTemplate loads a firm's template or returns 404.
func FindTemplate(ctx context.Context, firmID, templateID int64) (models.DocumentTemplate, error) {
	tmpl, err := model.Query[models.DocumentTemplate]().WhereEq("firm_id", firmID).WhereEq("id", templateID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.DocumentTemplate{}, httperr.NotFound()
	}

	return tmpl, err
}
