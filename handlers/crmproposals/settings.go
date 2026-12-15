package crmproposals

import (
	"context"
	"database/sql"
	"errors"
	"slices"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmproposals"
	"github.com/luisfelipeluis49/actaz/support/fees"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/oab"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const (
	templatesPath = "/erp/crm/propostas/modelos"
	minimumsPath  = "/erp/crm/propostas/tabela-seccional"
)

func findTemplate(ctx context.Context, firmID, id int64) (models.ProposalTemplate, error) {
	row, err := model.Query[models.ProposalTemplate]().WhereEq("firm_id", firmID).WhereEq("id", id).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.ProposalTemplate{}, httperr.NotFound()
	}

	return row, err
}

// Templates handles GET /erp/crm/propostas/modelos.
func Templates(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageProposalSettings()); err != nil {
		return web.Fail(err)
	}
	firm := *tenancy.CurrentFirm(r)
	views, err := loadTemplateViews(r, firm.ID)
	if err != nil {
		return web.Fail(err)
	}

	return confidentialPage(r, pages.ProposalsTemplates{
		Firm: firm, Templates: views, DefaultTerms: crmproposals.DefaultTerms(),
	})
}

func loadTemplateViews(r *web.Request, firmID int64) ([]pages.ProposalTemplateView, error) {
	rows, err := model.Query[models.ProposalTemplate]().WhereEq("firm_id", firmID).OrderBy("name").Get(r)
	if err != nil {
		return nil, err
	}
	views := make([]pages.ProposalTemplateView, 0, len(rows))
	for _, row := range rows {
		terms, err := crmproposals.DecryptTerms(r, row.Defaults)
		if err != nil {
			return nil, err
		}
		views = append(views, pages.ProposalTemplateView{
			ID: row.ID, Name: row.Name, PracticeArea: row.PracticeArea, Terms: terms,
		})
	}

	return views, nil
}

// TemplateInput validates creating or updating a proposal template.
type TemplateInput struct {
	Name         string                     `json:"name"`
	PracticeArea *string                    `json:"practice_area"`
	Terms        crmproposals.ProposalTerms `json:"terms"`
}

// Authorize passes authenticated requests.
func (TemplateInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules validates template name length and presence.
func (f *TemplateInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Name, rule.Required.Message("Informe o nome do modelo."), rule.Max(100).Message("Use até :max caracteres.")),
	)
}

// CreateTemplate handles POST /erp/crm/propostas/modelos.
func CreateTemplate(r *web.Request) *web.Response { return saveTemplate(r, nil) }

// UpdateTemplate handles PATCH /erp/crm/propostas/modelos/{id}.
func UpdateTemplate(r *web.Request) *web.Response {
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}

	return saveTemplate(r, &id)
}

func saveTemplate(r *web.Request, id *int64) *web.Response {
	if err := auth.Authorize(r, policies.ManageProposalSettings()); err != nil {
		return web.Fail(err)
	}
	firmID := tenancy.FirmID(r)
	if id != nil {
		if _, err := findTemplate(r, firmID, *id); err != nil {
			return web.Fail(err)
		}
	}
	if err := validateAndPersistTemplate(r, firmID, id); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(templatesPath)
}

func validateAndPersistTemplate(r *web.Request, firmID int64, id *int64) error {
	input, err := r.Validate[TemplateInput]()
	if err != nil {
		return err
	}
	if err := checkTemplateInput(r, &input); err != nil {
		return err
	}
	sealed, err := crmproposals.EncryptJSON(r, input.Terms)
	if err != nil {
		return err
	}
	return writeTemplateRow(r, firmID, id, strings.TrimSpace(input.Name), input.PracticeArea, sealed)
}

func writeTemplateRow(ctx context.Context, firmID int64, id *int64, name string, area *string, sealed string) error {
	if id != nil {
		_, err := db.Exec(ctx, `UPDATE proposal_templates SET name = ?, practice_area = ?, defaults = ? WHERE firm_id = ? AND id = ?`,
			name, area, sealed, firmID, *id)
		return err
	}
	_, err := db.Exec(ctx, `INSERT INTO proposal_templates (firm_id, name, practice_area, defaults) VALUES (?, ?, ?, ?)`,
		firmID, name, area, sealed)
	return err
}

func checkTemplateInput(ctx context.Context, input *TemplateInput) error {
	if err := input.Terms.ValidateSize(); err != nil {
		return err
	}
	if err := validateArea(input.PracticeArea); err != nil {
		return err
	}
	if input.Terms.Fee.Mode == nil || !input.Terms.Fee.Mode.Valid() {
		return httperr.Field("terms", "Selecione a modalidade de honorários do modelo.")
	}
	if input.Terms.Scope != nil && *input.Terms.Scope != "all" && *input.Terms.Scope != "specific" {
		return httperr.Field("terms", "Selecione um alcance de patrocínio válido.")
	}
	if _, err := crmproposals.ValidUntil(crmproposals.Today(ctx), derefDays(input.Terms.ValidityDays)); err != nil {
		return err
	}
	input.Terms.MinimumID, input.Terms.ServiceUF = nil, nil
	return nil
}

func derefDays(v *int) int {
	if v == nil {
		return 0
	}
	return *v
}

// DeleteTemplate handles DELETE /erp/crm/propostas/modelos/{id}.
func DeleteTemplate(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageProposalSettings()); err != nil {
		return web.Fail(err)
	}
	firmID := tenancy.FirmID(r)
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	if _, err := findTemplate(r, firmID, id); err != nil {
		return web.Fail(err)
	}
	if _, err := db.Exec(r, "DELETE FROM proposal_templates WHERE firm_id = ? AND id = ?", firmID, id); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(templatesPath)
}

// Minimums handles GET /erp/crm/propostas/tabela-seccional.
func Minimums(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageProposalSettings()); err != nil {
		return web.Fail(err)
	}
	firm := *tenancy.CurrentFirm(r)
	rows, err := model.Query[models.SeccionalFeeMinimum]().WhereEq("firm_id", firm.ID).OrderBy("uf").OrderBy("service").Get(r)
	if err != nil {
		return web.Fail(err)
	}
	if rows == nil {
		rows = []models.SeccionalFeeMinimum{}
	}
	defaultUF, err := crmproposals.DefaultUF(r, firm.ID)
	if err != nil {
		return web.Fail(err)
	}
	return confidentialPage(r, pages.ProposalsMinimums{Firm: firm, Minimums: rows, States: oab.Sections, DefaultUF: defaultUF})
}

// MinimumInput validates creating or updating a seccional minimum fee.
type MinimumInput struct {
	UF           string  `json:"uf"`
	Service      string  `json:"service"`
	PracticeArea *string `json:"practice_area"`
	MinimumCents int64   `json:"minimum_cents"`
}

// Authorize passes authenticated requests.
func (MinimumInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules validates minimum service name.
func (f *MinimumInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Service, rule.Required.Message("Informe o serviço."), rule.Max(120).Message("Use até :max caracteres.")),
	)
}

// CreateMinimum handles POST /erp/crm/propostas/tabela-seccional.
func CreateMinimum(r *web.Request) *web.Response { return saveMinimum(r, nil) }

// UpdateMinimum handles PATCH /erp/crm/propostas/tabela-seccional/{id}.
func UpdateMinimum(r *web.Request) *web.Response {
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}

	return saveMinimum(r, &id)
}

func saveMinimum(r *web.Request, id *int64) *web.Response {
	if err := auth.Authorize(r, policies.ManageProposalSettings()); err != nil {
		return web.Fail(err)
	}
	firmID := tenancy.FirmID(r)
	if id != nil {
		if _, err := crmproposals.FindMinimum(r, firmID, *id); err != nil {
			return web.Fail(err)
		}
	}
	if err := validateAndPersistMinimum(r, firmID, id); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(minimumsPath)
}

func validateAndPersistMinimum(r *web.Request, firmID int64, id *int64) error {
	input, err := r.Validate[MinimumInput]()
	if err != nil {
		return err
	}
	if err := checkMinimumFields(input); err != nil {
		return err
	}
	service := strings.TrimSpace(input.Service)
	if id != nil {
		_, err = db.Exec(r, `UPDATE seccional_fee_minimums SET uf = ?, service = ?, practice_area = ?, minimum_cents = ? WHERE firm_id = ? AND id = ?`,
			input.UF, service, input.PracticeArea, input.MinimumCents, firmID, *id)
		return err
	}
	_, err = db.Exec(r, `INSERT INTO seccional_fee_minimums (firm_id, uf, service, practice_area, minimum_cents) VALUES (?, ?, ?, ?, ?)`,
		firmID, input.UF, service, input.PracticeArea, input.MinimumCents)

	return err
}

func checkMinimumFields(input MinimumInput) error {
	if err := validateArea(input.PracticeArea); err != nil {
		return err
	}
	if err := validateUF(input.UF); err != nil {
		return err
	}
	if input.MinimumCents < 1 || input.MinimumCents > fees.MaxCents {
		return httperr.Field("minimum_cents", "Informe um mínimo positivo em reais até R$ 10.000.000.000,00.")
	}

	return nil
}

// DeleteMinimum handles DELETE /erp/crm/propostas/tabela-seccional/{id}.
func DeleteMinimum(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageProposalSettings()); err != nil {
		return web.Fail(err)
	}
	firmID := tenancy.FirmID(r)
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	if _, err := crmproposals.FindMinimum(r, firmID, id); err != nil {
		return web.Fail(err)
	}
	if _, err := db.Exec(r, "DELETE FROM seccional_fee_minimums WHERE firm_id = ? AND id = ?", firmID, id); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(minimumsPath)
}

// DefaultUFInput validates PATCH /erp/crm/propostas/uf-padrao.
type DefaultUFInput struct {
	UF string `json:"uf"`
}

// Authorize passes authenticated requests.
func (DefaultUFInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules satisfies validation.Validatable.
func (f *DefaultUFInput) Rules() validation.Rules { return validation.For(f) }

// UpdateDefaultUF handles PATCH /erp/crm/propostas/uf-padrao.
func UpdateDefaultUF(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageProposalSettings()); err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[DefaultUFInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := validateUF(input.UF); err != nil {
		return web.Fail(err)
	}
	if _, err := db.Exec(r, "UPDATE firms SET proposal_default_uf = ? WHERE id = ?", input.UF, tenancy.FirmID(r)); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(minimumsPath)
}

func validateArea(area *string) error {
	if area != nil && !slices.Contains(models.PracticeAreas, *area) {
		return httperr.Field("practice_area", "Selecione uma área de atuação válida.")
	}

	return nil
}

func validateUF(uf string) error {
	if !slices.Contains(oab.Sections, uf) {
		return httperr.Field("uf", "Selecione uma UF válida.")
	}

	return nil
}
