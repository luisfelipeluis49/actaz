package doctemplates

import (
	"database/sql"
	"errors"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/doctemplates"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Index serves GET /erp/juridico/modelos.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.AccessDocumentTemplates()); err != nil {
		return web.Fail(err)
	}
	page, err := buildIndexPage(r)
	if err != nil {
		return web.Fail(err)
	}

	inertia.EncryptHistory(r)
	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildIndexPage(r *web.Request) (pages.DocumentTemplatesIndex, error) {
	firm := *tenancy.CurrentFirm(r)
	canManage := tenancy.Can(r, models.PermissionManageTemplates)
	canGenerate := tenancy.Can(r, models.PermissionUseTemplates)
	clauses, err := loadClausesForIndex(r, firm.ID, canManage)
	if err != nil {
		return pages.DocumentTemplatesIndex{}, err
	}
	templates, err := loadTemplatesForIndex(r, firm.ID, canManage)
	if err != nil {
		return pages.DocumentTemplatesIndex{}, err
	}

	return pages.DocumentTemplatesIndex{
		Firm: firm, Clauses: clauses, Templates: templates,
		Categories: models.ClauseCategories, DocumentTypes: models.DocumentKinds,
		Fields: fieldCatalogRows(), CanManage: canManage, CanGenerate: canGenerate,
	}, nil
}

func loadClausesForIndex(r *web.Request, firmID int64, canManage bool) ([]pages.DocumentTemplateClauseRow, error) {
	if !canManage {
		return []pages.DocumentTemplateClauseRow{}, nil
	}
	rows, err := model.Query[models.DocumentClause]().WhereEq("firm_id", firmID).OrderByDesc("id").Limit(200).Get(r)
	if err != nil {
		return nil, err
	}
	out := make([]pages.DocumentTemplateClauseRow, 0, len(rows))
	for _, c := range rows {
		row, err := toClauseRow(r, firmID, c)
		if err != nil {
			return nil, err
		}
		out = append(out, row)
	}

	return out, nil
}

func toClauseRow(r *web.Request, firmID int64, c models.DocumentClause) (pages.DocumentTemplateClauseRow, error) {
	body, verNum, err := loadClauseCurrentVersion(r, firmID, c.CurrentVersionID)
	if err != nil {
		return pages.DocumentTemplateClauseRow{}, err
	}

	return pages.DocumentTemplateClauseRow{
		ID: c.ID, Category: c.Category, Title: c.Title, Tags: c.Tags,
		AppliesTo: c.AppliesTo, Active: c.Active, Revision: c.Revision,
		Body: body, VersionNumber: verNum, Starter: strings.HasPrefix(c.Title, svc.StarterPrefix),
	}, nil
}

func loadClauseCurrentVersion(r *web.Request, firmID int64, versionID *int64) (*string, *int32, error) {
	if versionID == nil {
		return nil, nil, nil
	}
	ver, err := model.Query[models.DocumentClauseVersion]().
		WhereEq("firm_id", firmID).WhereEq("id", *versionID).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil, nil
	}
	if err != nil {
		return nil, nil, err
	}

	return &ver.Body, &ver.VersionNumber, nil
}

func loadTemplatesForIndex(r *web.Request, firmID int64, canManage bool) ([]pages.DocumentTemplateRow, error) {
	rows, err := model.Query[models.DocumentTemplate]().WhereEq("firm_id", firmID).OrderByDesc("id").Limit(100).Get(r)
	if err != nil {
		return nil, err
	}
	out := make([]pages.DocumentTemplateRow, 0, len(rows))
	for _, tmpl := range rows {
		if !canManage && (tmpl.PublishedVersionID == nil || tmpl.Restricted) {
			continue
		}
		row, err := toTemplateRow(r, firmID, tmpl, canManage)
		if err != nil {
			return nil, err
		}
		out = append(out, row)
	}

	return out, nil
}

func toTemplateRow(r *web.Request, firmID int64, tmpl models.DocumentTemplate, canManage bool) (pages.DocumentTemplateRow, error) {
	versions, err := loadTemplateVersions(r, firmID, tmpl, canManage)
	if err != nil {
		return pages.DocumentTemplateRow{}, err
	}
	source, err := loadPublishedTemplateSource(r, firmID, tmpl.PublishedVersionID, canManage)
	if err != nil {
		return pages.DocumentTemplateRow{}, err
	}

	return pages.DocumentTemplateRow{
		ID: tmpl.ID, Name: tmpl.Name, DocumentType: tmpl.DocumentType, Restricted: tmpl.Restricted,
		Revision: tmpl.Revision, PublishedVersionID: tmpl.PublishedVersionID, Source: source,
		Versions: versions, Starter: strings.HasPrefix(tmpl.Name, svc.StarterPrefix),
	}, nil
}

func loadTemplateVersions(r *web.Request, firmID int64, tmpl models.DocumentTemplate, canManage bool) ([]pages.DocumentTemplateVersionRow, error) {
	if !canManage {
		return []pages.DocumentTemplateVersionRow{}, nil
	}
	rows, err := model.Query[models.DocumentTemplateVersion]().
		WhereEq("firm_id", firmID).WhereEq("template_id", tmpl.ID).
		OrderByDesc("version_number").Limit(20).Get(r)
	if err != nil {
		return nil, err
	}
	out := make([]pages.DocumentTemplateVersionRow, 0, len(rows))
	for _, v := range rows {
		pub := tmpl.PublishedVersionID != nil && *tmpl.PublishedVersionID == v.ID
		out = append(out, pages.DocumentTemplateVersionRow{
			ID: v.ID, VersionNumber: v.VersionNumber, Published: pub, ChangeNote: v.ChangeNote,
		})
	}

	return out, nil
}

func loadPublishedTemplateSource(r *web.Request, firmID int64, publishedID *int64, canManage bool) (*string, error) {
	if !canManage || publishedID == nil {
		return nil, nil
	}
	ver, err := model.Query[models.DocumentTemplateVersion]().
		WhereEq("firm_id", firmID).WhereEq("id", *publishedID).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}

	return &ver.Source, nil
}

func fieldCatalogRows() []pages.DocumentTemplateFieldRow {
	out := make([]pages.DocumentTemplateFieldRow, 0, len(svc.Fields))
	for _, f := range svc.Fields {
		out = append(out, pages.DocumentTemplateFieldRow{Name: f.Name, Label: f.Label, Source: f.Source})
	}

	return out
}
