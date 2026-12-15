package doctemplates

import (
	"context"
	"encoding/json"
	"sort"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ValidRequestID checks the client-supplied idempotency key (8..64 chars, [A-Za-z0-9_-]).
func ValidRequestID(value string) bool {
	if len(value) < 8 || len(value) > 64 {
		return false
	}
	for i := range len(value) {
		if !isReqIDChar(value[i]) {
			return false
		}
	}

	return true
}

func isReqIDChar(c byte) bool {
	return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' || c == '_'
}

// PreviewField is one merge field as shown on the generation review page.
type PreviewField struct {
	Name   string  `json:"name"`
	Label  string  `json:"label"`
	Value  *string `json:"value"`
	Status string  `json:"status"`
}

// Preview holds the template metadata and resolved field state for the review page.
type Preview struct {
	Template    models.DocumentTemplate
	Version     models.DocumentTemplateVersion
	Fields      []PreviewField
	Missing     []string
	CaseVisible bool
}

// GenerateInput carries the parameters for draft generation.
type GenerateInput struct {
	RequestID    string
	LegalCaseID  *int64
	ContactID    *int64
	ManualValues map[string]string
}

type loadedTemplate struct {
	template         models.DocumentTemplate
	version          models.DocumentTemplateVersion
	nodes            []Node
	clauses          map[int64][]Node
	clauseVersionIDs []int64
	usedFields       map[string]struct{}
	resolved         Resolved
}

// PreviewDraft loads a published template and resolves merge fields for review.
func PreviewDraft(ctx context.Context, user *models.User, firmID, templateID int64, legalCaseID, contactID *int64) (Preview, error) {
	loaded, err := loadPublishedTemplate(ctx, user, firmID, templateID, legalCaseID, contactID)
	if err != nil {
		return Preview{}, err
	}
	missing := findMissingFields(loaded, loaded.resolved.Values)

	return Preview{
		Template:    loaded.template,
		Version:     loaded.version,
		Fields:      buildPreviewFields(loaded, missing),
		Missing:     sortedSet(missing),
		CaseVisible: loaded.resolved.Case != nil,
	}, nil
}

func buildPreviewFields(loaded loadedTemplate, missing map[string]struct{}) []PreviewField {
	out := make([]PreviewField, 0, len(Fields))
	for _, spec := range Fields {
		if _, ok := loaded.usedFields[spec.Name]; !ok {
			continue
		}
		out = append(out, toPreviewField(spec, loaded.resolved.Values, missing))
	}

	return out
}

func toPreviewField(spec FieldSpec, values Values, missing map[string]struct{}) PreviewField {
	val, hasVal := values[spec.Name]
	if hasVal {
		return PreviewField{Name: spec.Name, Label: spec.Label, Value: &val, Status: "preenchido"}
	}
	status := "opcional"
	if _, isMissing := missing[spec.Name]; isMissing {
		status = "ausente"
	}

	return PreviewField{Name: spec.Name, Label: spec.Label, Status: status}
}

func loadPublishedTemplate(ctx context.Context, user *models.User, firmID, templateID int64, legalCaseID, contactID *int64) (loadedTemplate, error) {
	tmpl, err := FindTemplate(ctx, firmID, templateID)
	if err != nil {
		return loadedTemplate{}, err
	}
	if tmpl.PublishedVersionID == nil {
		return loadedTemplate{}, httperr.Field("template_id", "Este modelo não tem versão publicada.")
	}
	canManage := tenancy.Can(ctx, models.PermissionManageTemplates)
	if tmpl.Restricted && !canManage {
		return loadedTemplate{}, httperr.Forbidden()
	}

	return assembleLoadedTemplate(ctx, user, firmID, tmpl, *tmpl.PublishedVersionID, legalCaseID, contactID, canManage)
}

func assembleLoadedTemplate(ctx context.Context, user *models.User, firmID int64, tmpl models.DocumentTemplate, versionID int64, legalCaseID, contactID *int64, canManage bool) (loadedTemplate, error) {
	ver, parsed, err := loadParsedTemplateVersion(ctx, firmID, versionID)
	if err != nil {
		return loadedTemplate{}, err
	}
	clauses, clauseVerIDs, usedFields, err := loadPinnedClauses(ctx, firmID, ver.ClauseRefs, parsed.Fields)
	if err != nil {
		return loadedTemplate{}, err
	}
	resolved, err := Resolve(ctx, user, firmID, legalCaseID, contactID, canManage)
	if err != nil {
		return loadedTemplate{}, err
	}

	return loadedTemplate{
		template: tmpl, version: ver, nodes: parsed.Nodes, clauses: clauses,
		clauseVersionIDs: clauseVerIDs, usedFields: usedFields, resolved: resolved,
	}, nil
}

func loadParsedTemplateVersion(ctx context.Context, firmID, versionID int64) (models.DocumentTemplateVersion, Parsed, error) {
	ver, err := model.Query[models.DocumentTemplateVersion]().WhereEq("firm_id", firmID).WhereEq("id", versionID).First(ctx)
	if err != nil {
		return models.DocumentTemplateVersion{}, Parsed{}, err
	}
	parsed, err := Parse(ver.Source, ContextTemplate)
	if err != nil {
		return models.DocumentTemplateVersion{}, Parsed{}, httperr.Field("source", err.Error())
	}

	return ver, parsed, nil
}

func loadPinnedClauses(ctx context.Context, firmID int64, clauseRefsJSON string, initial map[string]struct{}) (map[int64][]Node, []int64, map[string]struct{}, error) {
	var pins []PinnedRef
	if err := json.Unmarshal([]byte(clauseRefsJSON), &pins); err != nil {
		return nil, nil, nil, err
	}
	clauses := make(map[int64][]Node, len(pins))
	verIDs := make([]int64, 0, len(pins))
	for _, pin := range pins {
		if err := addPinnedClause(ctx, firmID, pin, clauses, &verIDs, initial); err != nil {
			return nil, nil, nil, err
		}
	}

	return clauses, verIDs, initial, nil
}

func addPinnedClause(ctx context.Context, firmID int64, pin PinnedRef, clauses map[int64][]Node, verIDs *[]int64, initial map[string]struct{}) error {
	parsed, err := loadOnePinnedClause(ctx, firmID, pin.ClauseVersionID)
	if err != nil {
		return err
	}
	for f := range parsed.Fields {
		initial[f] = struct{}{}
	}
	clauses[pin.ClauseID] = parsed.Nodes
	*verIDs = append(*verIDs, pin.ClauseVersionID)

	return nil
}

func loadOnePinnedClause(ctx context.Context, firmID, versionID int64) (Parsed, error) {
	ver, err := model.Query[models.DocumentClauseVersion]().WhereEq("firm_id", firmID).WhereEq("id", versionID).First(ctx)
	if err != nil {
		return Parsed{}, err
	}
	parsed, err := Parse(ver.Body, ContextClause)
	if err != nil {
		return Parsed{}, httperr.Field("source", err.Error())
	}

	return parsed, nil
}

func findMissingFields(loaded loadedTemplate, values Values) map[string]struct{} {
	missing := MissingFields(loaded.nodes, values)
	for _, nodes := range loaded.clauses {
		for f := range MissingFields(nodes, values) {
			missing[f] = struct{}{}
		}
	}

	return missing
}

func sortedSet(set map[string]struct{}) []string {
	out := make([]string, 0, len(set))
	for k := range set {
		out = append(out, k)
	}
	sort.Strings(out)

	return out
}
