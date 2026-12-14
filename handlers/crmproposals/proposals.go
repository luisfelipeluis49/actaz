// Package crmproposals serves CRM fee proposal drafting, calculations,
// issuance snapshots, revisions, and firm settings (templates/seccional minimums).
package crmproposals

import (
	"context"
	"fmt"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/services/crmproposals"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/oab"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

func basePath(oppID int64) string {
	return fmt.Sprintf("/erp/crm/oportunidades/%d/propostas", oppID)
}

func versionPath(oppID, id int64) string {
	return fmt.Sprintf("%s/%d", basePath(oppID), id)
}

func oppContext(r *web.Request) (models.Firm, models.Opportunity, error) {
	id, err := r.PathInt("opportunity")
	if err != nil {
		return models.Firm{}, models.Opportunity{}, httperr.NotFound()
	}
	firm := *tenancy.CurrentFirm(r)
	opp, err := crmfunnel.FindOpportunity(r, firm.ID, id)

	return firm, opp, err
}

// Index handles GET /erp/crm/oportunidades/{opportunity}/propostas.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewProposals()); err != nil {
		return web.Fail(err)
	}
	firm, opp, err := oppContext(r)
	if err != nil {
		return web.Fail(err)
	}
	page, err := buildIndexPage(r, firm, opp)
	if err != nil {
		return web.Fail(err)
	}

	return confidentialPage(r, page)
}

func buildIndexPage(r *web.Request, firm models.Firm, opp models.Opportunity) (pages.ProposalsIndex, error) {
	canManage := policies.CanManageProposals(r)
	if err := crmproposals.Expire(r, firm.ID, opp.ID, crmproposals.Today(r)); err != nil {
		return pages.ProposalsIndex{}, err
	}
	versions, err := listVersions(r, firm.ID, opp.ID, canManage)
	if err != nil {
		return pages.ProposalsIndex{}, err
	}
	templates, mins, defaultUF, err := loadIndexOptions(r, firm.ID, string(opp.PracticeArea), canManage)
	if err != nil {
		return pages.ProposalsIndex{}, err
	}

	return pages.ProposalsIndex{
		Firm: firm, Opportunity: opp, Templates: templates, Versions: versions,
		CanManage: canManage, DefaultUF: defaultUF, Minimums: mins, States: oab.Sections,
		CanManageSettings: policies.CanManageProposalSettings(r),
	}, nil
}

func listVersions(r *web.Request, firmID, oppID int64, canManage bool) ([]pages.ProposalSummary, error) {
	rows, err := db.Select[pages.ProposalSummary](r, `SELECT id, series_id, version, status, valid_until FROM proposals
		WHERE firm_id = ? AND opportunity_id = ? AND (? OR status <> 'draft')
		ORDER BY COALESCE(series_id, id) DESC, version DESC`, firmID, oppID, canManage)
	if rows == nil {
		rows = []pages.ProposalSummary{}
	}

	return rows, err
}

func loadIndexOptions(r *web.Request, firmID int64, area string, canManage bool) ([]pages.ProposalTemplateChoice, []models.SeccionalFeeMinimum, *string, error) {
	defaultUF, err := crmproposals.DefaultUF(r, firmID)
	if err != nil || !canManage {
		return []pages.ProposalTemplateChoice{}, []models.SeccionalFeeMinimum{}, defaultUF, err
	}
	templates, err := db.Select[pages.ProposalTemplateChoice](r, `SELECT id, name FROM proposal_templates
		WHERE firm_id = ? AND (practice_area IS NULL OR practice_area = ?) ORDER BY name, id`, firmID, area)
	if err != nil {
		return nil, nil, nil, err
	}
	if templates == nil {
		templates = []pages.ProposalTemplateChoice{}
	}
	mins, err := areaMinimums(r, firmID, area)

	return templates, mins, defaultUF, err
}

type templateRef struct {
	TemplateID *int64 `json:"template_id"`
}

type minimumRef struct {
	MinimumID *int64 `json:"minimum_id"`
}

type pricingRef struct {
	Pricing *minimumRef `json:"pricing"`
}

type termsRef struct {
	Terms *minimumRef `json:"terms"`
}

// CreateInput validates POST /erp/crm/oportunidades/{opportunity}/propostas.
type CreateInput struct {
	TemplateID *int64                      `json:"template_id"`
	Pricing    *crmproposals.ProposalTerms `json:"pricing"`
}

// Authorize passes authenticated requests; ManageProposals checks the profile.
func (CreateInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules satisfies validation.Validatable.
func (f *CreateInput) Rules() validation.Rules { return validation.For(f) }

// Store handles POST /erp/crm/oportunidades/{opportunity}/propostas.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageProposals()); err != nil {
		return web.Fail(err)
	}
	firm, opp, err := oppContext(r)
	if err != nil {
		return web.Fail(err)
	}
	terms, err := buildInitialTerms(r, firm.ID, opp)
	if err != nil {
		return web.Fail(err)
	}
	id, err := createDraftInTx(r, firm.ID, opp.ID, terms)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(versionPath(opp.ID, id))
}

func buildInitialTerms(r *web.Request, firmID int64, opp models.Opportunity) (crmproposals.ProposalTerms, error) {
	if err := verifyCreateRefs(r, firmID); err != nil {
		return crmproposals.ProposalTerms{}, err
	}
	input, err := r.Validate[CreateInput]()
	if err != nil {
		return crmproposals.ProposalTerms{}, err
	}
	terms, err := resolveTemplateTerms(r, firmID, opp, input.TemplateID)
	if err != nil {
		return crmproposals.ProposalTerms{}, err
	}

	return mergePricingDefaults(r, firmID, terms, input.Pricing)
}

func verifyCreateRefs(r *web.Request, firmID int64) error {
	if ref, err := r.Bind[templateRef](); err == nil && ref.TemplateID != nil {
		if _, err := findTemplate(r, firmID, *ref.TemplateID); err != nil {
			return err
		}
	}
	if ref, err := r.Bind[pricingRef](); err == nil && ref.Pricing != nil && ref.Pricing.MinimumID != nil {
		_, err := crmproposals.FindMinimum(r, firmID, *ref.Pricing.MinimumID)
		return err
	}

	return nil
}

func resolveTemplateTerms(r *web.Request, firmID int64, opp models.Opportunity, templateID *int64) (crmproposals.ProposalTerms, error) {
	if templateID == nil {
		return crmproposals.DefaultTerms(), nil
	}
	tpl, err := findTemplate(r, firmID, *templateID)
	if err != nil {
		return crmproposals.ProposalTerms{}, err
	}
	if tpl.PracticeArea != nil && *tpl.PracticeArea != string(opp.PracticeArea) {
		return crmproposals.ProposalTerms{}, httperr.Field("template_id", "Selecione um modelo para a área desta oportunidade.")
	}

	return crmproposals.DecryptTerms(r, tpl.Defaults)
}

func mergePricingDefaults(r *web.Request, firmID int64, terms crmproposals.ProposalTerms, pricing *crmproposals.ProposalTerms) (crmproposals.ProposalTerms, error) {
	if pricing != nil {
		terms.Fee, terms.ServiceUF, terms.MinimumID = pricing.Fee, pricing.ServiceUF, pricing.MinimumID
	}
	if terms.ServiceUF == nil {
		uf, err := crmproposals.DefaultUF(r, firmID)
		if err != nil {
			return crmproposals.ProposalTerms{}, err
		}
		terms.ServiceUF = uf
	}
	if err := terms.ValidateSize(); err != nil {
		return crmproposals.ProposalTerms{}, err
	}

	return terms, verifyMinimum(r, firmID, terms)
}

func createDraftInTx(r *web.Request, firmID, oppID int64, terms crmproposals.ProposalTerms) (int64, error) {
	actorID := models.CurrentUser(r).ID
	var id int64
	err := db.Transaction(r, func(ctx context.Context) error {
		if err := crmproposals.LockOpportunity(ctx, firmID, oppID); err != nil {
			return err
		}
		var txErr error
		id, txErr = crmproposals.CreateDraft(ctx, firmID, oppID, actorID, terms, nil)

		return txErr
	})

	return id, err
}

// TermsInput validates fee calculation and draft update payloads.
type TermsInput struct {
	Terms crmproposals.ProposalTerms `json:"terms"`
}

// Authorize passes authenticated requests.
func (TermsInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules satisfies validation.Validatable.
func (f *TermsInput) Rules() validation.Rules { return validation.For(f) }

// Calculate handles POST /erp/crm/oportunidades/{opportunity}/propostas/calculo.
func Calculate(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageProposals()); err != nil {
		return web.Fail(err)
	}
	firm, opp, err := oppContext(r)
	if err != nil {
		return web.Fail(err)
	}
	terms, err := validateTermsInput(r, firm.ID)
	if err != nil {
		return web.Fail(err)
	}
	assessment, _, _, err := crmproposals.Calculate(r, firm.ID, opp, terms)
	if err != nil {
		return web.Fail(err)
	}

	return web.JSON(assessment).WithHeader("Cache-Control", "private, no-store")
}

func validateTermsInput(r *web.Request, firmID int64) (crmproposals.ProposalTerms, error) {
	if ref, err := r.Bind[termsRef](); err == nil && ref.Terms != nil && ref.Terms.MinimumID != nil {
		if _, err := crmproposals.FindMinimum(r, firmID, *ref.Terms.MinimumID); err != nil {
			return crmproposals.ProposalTerms{}, err
		}
	}
	input, err := r.Validate[TermsInput]()
	if err != nil {
		return crmproposals.ProposalTerms{}, err
	}
	if err := input.Terms.ValidateSize(); err != nil {
		return crmproposals.ProposalTerms{}, err
	}

	return input.Terms, verifyMinimum(r, firmID, input.Terms)
}

func verifyMinimum(ctx context.Context, firmID int64, terms crmproposals.ProposalTerms) error {
	if terms.MinimumID == nil {
		return nil
	}
	_, err := crmproposals.FindMinimum(ctx, firmID, *terms.MinimumID)

	return err
}

func areaMinimums(ctx context.Context, firmID int64, area string) ([]models.SeccionalFeeMinimum, error) {
	rows, err := db.Select[models.SeccionalFeeMinimum](ctx, `SELECT * FROM seccional_fee_minimums
		WHERE firm_id = ? AND (practice_area IS NULL OR practice_area = ?) ORDER BY uf, service, id`, firmID, area)
	if rows == nil {
		rows = []models.SeccionalFeeMinimum{}
	}

	return rows, err
}

func confidentialPage(r *web.Request, page inertia.Page) *web.Response {
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}
