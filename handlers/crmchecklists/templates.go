// Package crmchecklists serves intake checklist templates and contact checklists.
package crmchecklists

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"slices"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const templatesPath = "/erp/crm/checklist-templates"

// TemplateItemInput validates one item inside an intake checklist template.
type TemplateItemInput struct {
	Label    string `json:"label"`
	Kind     string `json:"kind"`
	Required bool   `json:"required"`
}

// Rules validates an item's label and kind in pt-BR.
func (f *TemplateItemInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Label, rule.Required.Message("Informe o nome do item."), rule.Max(120).Message("Use até :max caracteres.")),
		rule.Field(&f.Kind, rule.Required.Message("Selecione um tipo de item válido."), rule.In(models.ChecklistItemKinds...).Message("Selecione um tipo de item válido.")),
	)
}

// TemplateInput validates creating or updating an intake checklist template.
type TemplateInput struct {
	Name         string              `json:"name"`
	PracticeArea *string             `json:"practice_area"`
	Items        []TemplateItemInput `json:"items"`
}

// Authorize passes authenticated requests to the handler's administrator check.
func (TemplateInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules validates template name and item bounds in pt-BR.
func (f *TemplateInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Name, rule.Required.Message("Informe o nome do modelo."), rule.Max(80).Message("Use até :max caracteres.")),
		rule.Field(&f.Items, rule.Required.Message("Adicione pelo menos um item."), rule.Min(1).Message("Adicione pelo menos um item."), rule.Max(30).Message("Adicione até :max itens.")),
	)
}

// Index handles GET /erp/crm/checklist-templates.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageChecklistTemplates()); err != nil {
		return web.Fail(err)
	}
	firm := *tenancy.CurrentFirm(r)
	templates, err := db.Select[pages.ChecklistTemplateRow](r, `SELECT id, name, practice_area, items
		FROM intake_checklist_templates WHERE firm_id = ? ORDER BY name, id`, firm.ID)
	if err != nil {
		return web.Fail(err)
	}
	if templates == nil {
		templates = []pages.ChecklistTemplateRow{}
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, pages.ChecklistTemplates{Firm: firm, Templates: templates}).
		WithHeader("Cache-Control", "private, no-store")
}

// Store handles POST /erp/crm/checklist-templates.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageChecklistTemplates()); err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[TemplateInput]()
	if err != nil {
		return web.Fail(err)
	}
	name, area, itemsJSON, err := cleanTemplateFields(input)
	if err != nil {
		return web.Fail(err)
	}
	if err := createTemplate(r, tenancy.FirmID(r), models.CurrentUser(r).ID, name, area, itemsJSON); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(templatesPath)
}

// Update handles PATCH /erp/crm/checklist-templates/{id}.
func Update(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageChecklistTemplates()); err != nil {
		return web.Fail(err)
	}
	tmpl, err := findTemplateFromRoute(r, "id")
	if err == nil {
		err = saveTemplateUpdate(r, tmpl)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(templatesPath)
}

func saveTemplateUpdate(r *web.Request, tmpl models.IntakeChecklistTemplate) error {
	input, err := r.Validate[TemplateInput]()
	if err != nil {
		return err
	}
	name, area, itemsJSON, err := cleanTemplateFields(input)
	if err != nil {
		return err
	}

	return updateTemplate(r, tmpl.FirmID, tmpl.ID, models.CurrentUser(r).ID, name, area, itemsJSON)
}

func findTemplateFromRoute(r *web.Request, param string) (models.IntakeChecklistTemplate, error) {
	id, err := r.PathInt(param)
	if err != nil {
		return models.IntakeChecklistTemplate{}, httperr.NotFound()
	}

	return findTemplate(r, tenancy.FirmID(r), id)
}

func findTemplate(ctx context.Context, firmID, id int64) (models.IntakeChecklistTemplate, error) {
	row, err := model.Query[models.IntakeChecklistTemplate]().WhereEq("firm_id", firmID).WhereEq("id", id).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.IntakeChecklistTemplate{}, httperr.NotFound()
	}

	return row, err
}

func cleanTemplateFields(input TemplateInput) (string, *string, string, error) {
	var area *string
	if input.PracticeArea != nil && *input.PracticeArea != "" {
		if !slices.Contains(models.PracticeAreas, *input.PracticeArea) {
			return "", nil, "", httperr.Field("practice_area", "Selecione uma área de atuação válida.")
		}
		area = input.PracticeArea
	}
	name := strings.TrimSpace(input.Name)
	if name == "" {
		return "", nil, "", httperr.Field("name", "Informe o nome do modelo.")
	}
	items, err := cleanTemplateItems(input.Items)
	if err != nil {
		return "", nil, "", err
	}
	raw, _ := json.Marshal(items)

	return name, area, string(raw), nil
}

func cleanTemplateItems(in []TemplateItemInput) ([]models.ChecklistTemplateItem, error) {
	out := make([]models.ChecklistTemplateItem, 0, len(in))
	for i, item := range in {
		label := strings.TrimSpace(item.Label)
		if label == "" {
			return nil, httperr.Field(fmt.Sprintf("items.%d.label", i), "Informe o nome do item.")
		}
		out = append(out, models.ChecklistTemplateItem{Label: label, Kind: item.Kind, Required: item.Required})
	}

	return out, nil
}

func createTemplate(r *web.Request, firmID, actorID int64, name string, area *string, itemsJSON string) error {
	return db.Transaction(r, func(ctx context.Context) error {
		id, err := db.SelectOne[int64](ctx, `INSERT INTO intake_checklist_templates (firm_id, name, practice_area, items)
			VALUES (?, ?, ?, ?::jsonb) RETURNING id`, firmID, name, area, itemsJSON)
		if err != nil {
			return err
		}

		return logTemplateActivity(ctx, firmID, actorID, id, "intake_checklist_template.created")
	})
}

func updateTemplate(r *web.Request, firmID, id, actorID int64, name string, area *string, itemsJSON string) error {
	return db.Transaction(r, func(ctx context.Context) error {
		if _, err := db.Exec(ctx, `UPDATE intake_checklist_templates SET name = ?, practice_area = ?, items = ?::jsonb
			WHERE firm_id = ? AND id = ?`, name, area, itemsJSON, firmID, id); err != nil {
			return err
		}

		return logTemplateActivity(ctx, firmID, actorID, id, "intake_checklist_template.updated")
	})
}

func logTemplateActivity(ctx context.Context, firmID, actorID, id int64, action string) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: action,
		SubjectType: "IntakeChecklistTemplate", SubjectID: &id, Metadata: map[string]any{},
	})

	return err
}
