package stagnation

import (
	"cmp"
	"context"
	"database/sql"
	"errors"
	"slices"

	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/practiceareas"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Allowed threshold range, in calendar days.
const (
	minDays = 7
	maxDays = 730
)

var daysRules = []validation.Rule{
	rule.Required.Message("Informe o número de dias."),
	rule.Min(minDays).Message("Informe no mínimo 7 dias."),
	rule.Max(maxDays).Message("Informe no máximo 730 dias."),
}

// NewRuleInput is the form that adds a threshold: empty practice area is the firm default.
type NewRuleInput struct {
	PracticeArea *string `json:"practice_area"`
	Days         *int32  `json:"days"`
}

// Authorize sends guests to the login page before the form is validated.
func (NewRuleInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *NewRuleInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.PracticeArea, rule.Max(100).Message("Selecione uma área válida.")),
		rule.Field(&f.Days, daysRules...),
	)
}

// RuleDaysInput is the form that changes a threshold's days.
type RuleDaysInput struct {
	Days *int32 `json:"days"`
}

// Authorize sends guests to the login page before the form is validated.
func (RuleDaysInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *RuleDaysInput) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Days, daysRules...))
}

// RuleMeta is logged with every rule change.
type RuleMeta struct {
	PracticeArea *string `json:"practice_area"`
	Days         int32   `json:"days"`
}

// Rules renders Erp/Law/Stagnation/Rules, the firm's thresholds.
func Rules(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageStagnationRules()); err != nil {
		return web.Fail(err)
	}
	rules, err := model.Query[models.StagnationRule]().WhereEq("firm_id", tenancy.FirmID(r)).Get(r)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, pages.StagnationRules{Firm: *tenancy.CurrentFirm(r), Rules: ruleRows(rules), PracticeAreas: areaOptions()})
}

// ruleRows labels and orders the rules: the firm default first, then by label.
func ruleRows(rules []models.StagnationRule) []pages.RuleRow {
	rows := make([]pages.RuleRow, 0, len(rules))
	for _, item := range rules {
		rows = append(rows, pages.RuleRow{ID: item.ID, PracticeArea: item.PracticeArea, Label: areaLabel(item.PracticeArea), Days: item.Days})
	}
	slices.SortFunc(rows, func(a, b pages.RuleRow) int {
		return cmp.Or(boolRank(a.PracticeArea != nil, b.PracticeArea != nil), cmp.Compare(a.Label, b.Label))
	})

	return rows
}

func boolRank(a, b bool) int {
	switch {
	case a == b:
		return 0
	case !a:
		return -1
	}

	return 1
}

func areaLabel(slug *string) string {
	if slug == nil {
		return "Padrão do escritório"
	}
	if area, ok := practiceareas.Find(*slug); ok {
		return area.Title
	}

	return *slug
}

// StoreRule adds a threshold, once per practice area (or once for the firm default).
func StoreRule(r *web.Request) *web.Response {
	err := auth.Authorize(r, policies.ManageStagnationRules())
	var in NewRuleInput
	if err == nil {
		in, err = r.Validate[NewRuleInput]()
	}
	if err != nil {
		return web.Fail(err)
	}
	if refusal := createRule(r, in); refusal != nil {
		return refusal
	}

	return web.Redirect(rulesPath).With("status", "Regra cadastrada.")
}

func createRule(r *web.Request, in NewRuleInput) *web.Response {
	area := in.PracticeArea
	if area != nil && *area == "" {
		area = nil
	}
	if refusal := checkArea(r, area); refusal != nil {
		return refusal
	}
	row := models.StagnationRule{FirmID: tenancy.FirmID(r), PracticeArea: area, Days: *in.Days}
	if err := model.Create(r, &row); err != nil {
		return web.Fail(err)
	}

	return logRule(r, row, "stagnation_rule.created")
}

// checkArea refuses an unknown practice area and a second rule for the same area.
func checkArea(ctx context.Context, area *string) *web.Response {
	if area != nil {
		if _, ok := practiceareas.Find(*area); !ok {
			return web.Invalid("practice_area", "Selecione uma área válida.")
		}
	}
	taken, err := ruleTaken(ctx, area)
	if err != nil {
		return web.Fail(err)
	}
	if taken {
		return web.Invalid("practice_area", "Já existe uma regra para esta área. Altere a regra existente.")
	}

	return nil
}

func ruleTaken(ctx context.Context, area *string) (bool, error) {
	q := model.Query[models.StagnationRule]().WhereEq("firm_id", tenancy.FirmID(ctx))
	if area == nil {
		q = q.WhereNull("practice_area")
	} else {
		q = q.WhereEq("practice_area", *area)
	}

	return q.Exists(ctx)
}

// findRule is the firm's rule, or a 404 (also for another firm's rule).
func findRule(r *web.Request) (*models.StagnationRule, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return nil, err
	}
	row, err := model.Query[models.StagnationRule]().WhereEq("id", id).WhereEq("firm_id", tenancy.FirmID(r)).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, auth.DenyAsNotFound()
	}

	return &row, err
}

// UpdateRule changes a threshold's days.
func UpdateRule(r *web.Request) *web.Response {
	row, err := findRule(r)
	if err == nil {
		err = auth.Authorize(r, policies.ManageStagnationRules())
	}
	var in RuleDaysInput
	if err == nil {
		in, err = r.Validate[RuleDaysInput]()
	}
	if err == nil {
		err = model.Update(r, row, map[string]any{"days": *in.Days})
	}
	if err != nil {
		return web.Fail(err)
	}

	return logged(r, row, "stagnation_rule.updated", "Regra atualizada.")
}

func logged(r *web.Request, row *models.StagnationRule, action, status string) *web.Response {
	if refusal := logRule(r, *row, action); refusal != nil {
		return refusal
	}

	return web.Redirect(rulesPath).With("status", status)
}

// DestroyRule deletes a threshold.
func DestroyRule(r *web.Request) *web.Response {
	row, err := findRule(r)
	if err == nil {
		err = auth.Authorize(r, policies.ManageStagnationRules())
	}
	if err != nil {
		return web.Fail(err)
	}
	if refusal := logRule(r, *row, "stagnation_rule.deleted"); refusal != nil {
		return refusal
	}
	if err := model.Delete(r, row); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(rulesPath).With("status", "Regra excluída.")
}

func logRule(r *web.Request, row models.StagnationRule, action string) *web.Response {
	_, err := models.RecordActivity(r, models.Activity{
		FirmID: &row.FirmID, UserID: &models.CurrentUser(r).ID, Action: action, SubjectType: models.StagnationRuleSubject,
		SubjectID: &row.ID, Metadata: RuleMeta{PracticeArea: row.PracticeArea, Days: row.Days},
	})
	if err != nil {
		return web.Fail(err)
	}

	return nil
}
