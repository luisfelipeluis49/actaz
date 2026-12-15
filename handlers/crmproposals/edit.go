package crmproposals

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/services/crmproposals"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/oab"
	"github.com/luisfelipeluis49/actaz/support/sod"
)

func loadManagedProposal(r *web.Request) (models.Firm, models.Opportunity, models.Proposal, error) {
	if err := auth.Authorize(r, policies.ManageProposals()); err != nil {
		return models.Firm{}, models.Opportunity{}, models.Proposal{}, err
	}
	firm, opp, err := oppContext(r)
	if err != nil {
		return models.Firm{}, models.Opportunity{}, models.Proposal{}, err
	}
	id, err := r.PathInt("version")
	if err != nil {
		return models.Firm{}, models.Opportunity{}, models.Proposal{}, httperr.NotFound()
	}
	prop, err := crmproposals.Find(r, firm.ID, opp.ID, id)

	return firm, opp, prop, err
}

func loadViewable(r *web.Request) (models.Firm, models.Opportunity, models.Proposal, bool, error) {
	firm, opp, err := oppContext(r)
	if err != nil {
		return models.Firm{}, models.Opportunity{}, models.Proposal{}, false, err
	}
	id, err := r.PathInt("version")
	if err != nil {
		return models.Firm{}, models.Opportunity{}, models.Proposal{}, false, httperr.NotFound()
	}
	prop, err := crmproposals.Find(r, firm.ID, opp.ID, id)
	if err != nil {
		return models.Firm{}, models.Opportunity{}, models.Proposal{}, false, err
	}
	canManage := policies.CanManageProposals(r)
	if prop.Status == "draft" && !canManage {
		return models.Firm{}, models.Opportunity{}, models.Proposal{}, false, httperr.NotFound()
	}

	return refreshIfSent(r, firm, opp, prop, canManage)
}

func refreshIfSent(r *web.Request, firm models.Firm, opp models.Opportunity, prop models.Proposal, canManage bool) (models.Firm, models.Opportunity, models.Proposal, bool, error) {
	if prop.Status != "sent" {
		return firm, opp, prop, canManage, nil
	}
	if err := crmproposals.Expire(r, firm.ID, opp.ID, crmproposals.Today(r)); err != nil {
		return firm, opp, prop, canManage, err
	}
	prop, err := crmproposals.Find(r, firm.ID, opp.ID, prop.ID)

	return firm, opp, prop, canManage, err
}

// Show handles GET /erp/crm/oportunidades/{opportunity}/propostas/{version}.
func Show(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewProposals()); err != nil {
		return web.Fail(err)
	}
	firm, opp, prop, canManage, err := loadViewable(r)
	if err != nil {
		return web.Fail(err)
	}
	terms, err := crmproposals.DecryptTerms(r, prop.Terms)
	if err != nil {
		return web.Fail(err)
	}
	if prop.Status != "draft" {
		return renderIssuedShow(r, firm, opp, prop, terms, canManage)
	}

	return renderDraftEdit(r, firm, opp, prop, terms)
}

func renderIssuedShow(r *web.Request, firm models.Firm, opp models.Opportunity, prop models.Proposal, terms crmproposals.ProposalTerms, canManage bool) *web.Response {
	iss, err := decryptIssuance(r, prop)
	if err != nil {
		return web.Fail(err)
	}
	latest, err := latestSeriesProposalID(r, firm.ID, opp.ID, prop)
	if err != nil {
		return web.Fail(err)
	}
	var audit *map[string]any
	if canManage {
		audit = &iss
	}
	parties, cents := issuanceSummary(iss)

	return confidentialPage(r, pages.ProposalsShow{
		Firm: firm, Opportunity: opp, Proposal: prop, Terms: terms, Parties: parties,
		ContractualCents: cents, Audit: audit, CanManage: canManage, CanRevise: canManage && latest == prop.ID,
	})
}

func latestSeriesProposalID(r *web.Request, firmID, oppID int64, prop models.Proposal) (int64, error) {
	sid := prop.ID
	if prop.SeriesID != nil {
		sid = *prop.SeriesID
	}

	return db.SelectOne[int64](r, `SELECT id FROM proposals WHERE firm_id = ? AND opportunity_id = ?
		AND COALESCE(series_id, id) = ? ORDER BY version DESC LIMIT 1`, firmID, oppID, sid)
}

func renderDraftEdit(r *web.Request, firm models.Firm, opp models.Opportunity, prop models.Proposal, terms crmproposals.ProposalTerms) *web.Response {
	review, err := crmproposals.BuildReview(r, firm, opp, prop.CreatedBy, terms)
	if err != nil {
		return web.Fail(err)
	}
	defaultUF, err := crmproposals.DefaultUF(r, firm.ID)
	if err != nil {
		return web.Fail(err)
	}
	mins, err := areaMinimums(r, firm.ID, string(opp.PracticeArea))
	if err != nil {
		return web.Fail(err)
	}

	return confidentialPage(r, pages.ProposalsEdit{
		Firm: firm, Opportunity: opp, Proposal: prop, Terms: terms,
		Review: review, Digest: crmproposals.ReviewDigest(prop, opp, review),
		DefaultUF: defaultUF, Minimums: mins, States: oab.Sections,
	})
}

// Print handles GET /erp/crm/oportunidades/{opportunity}/propostas/{version}/imprimir.
func Print(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewProposals()); err != nil {
		return web.Fail(err)
	}
	_, opp, prop, _, err := loadViewable(r)
	if err != nil {
		return web.Fail(err)
	}
	iss, terms, err := loadIssuedPrintData(r, prop)
	if err != nil {
		return web.Fail(err)
	}
	parties, cents := issuanceSummary(iss)

	return confidentialPage(r, pages.ProposalsPrint{
		OpportunityID: opp.ID, Proposal: prop, Terms: terms, Parties: parties, ContractualCents: cents,
	})
}

func loadIssuedPrintData(r *web.Request, prop models.Proposal) (map[string]any, crmproposals.ProposalTerms, error) {
	iss, err := decryptIssuance(r, prop)
	if err != nil {
		return nil, crmproposals.ProposalTerms{}, err
	}
	terms, err := crmproposals.DecryptTerms(r, prop.Terms)

	return iss, terms, err
}

func decryptIssuance(r *web.Request, prop models.Proposal) (map[string]any, error) {
	if prop.Issuance == nil {
		return nil, httperr.NotFound()
	}
	var out map[string]any
	err := crmproposals.DecryptJSON(r, *prop.Issuance, &out)

	return out, err
}

func issuanceSummary(iss map[string]any) (any, any) {
	review, _ := iss["review"].(map[string]any)
	if review == nil {
		return nil, nil
	}
	assessment, _ := review["assessment"].(map[string]any)
	if assessment == nil {
		return review["parties"], nil
	}

	return review["parties"], assessment["contractual_cents"]
}

// Update handles PATCH /erp/crm/oportunidades/{opportunity}/propostas/{version}.
func Update(r *web.Request) *web.Response {
	firm, opp, prop, err := loadManagedProposal(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := saveDraftTerms(r, firm.ID, opp.ID, prop.ID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(versionPath(opp.ID, prop.ID))
}

func saveDraftTerms(r *web.Request, firmID, oppID, id int64) error {
	terms, err := validateTermsInput(r, firmID)
	if err != nil {
		return err
	}
	sealed, err := crmproposals.EncryptJSON(r, terms)
	if err != nil {
		return err
	}
	_, err = db.SelectOne[int64](r, `UPDATE proposals SET terms = ? WHERE firm_id = ? AND opportunity_id = ?
		AND id = ? AND status = 'draft' RETURNING id`, sealed, firmID, oppID, id)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.Field("proposal", "Crie uma revisão em rascunho para editar uma versão emitida.")
	}

	return err
}

// SendInput validates issuing a draft proposal.
type SendInput struct {
	Digest        string   `json:"digest"`
	Confirmations []string `json:"confirmations"`
}

// Authorize passes authenticated requests.
func (SendInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules validates digest length.
func (f *SendInput) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Digest, rule.Max(64)))
}

// Send handles POST /erp/crm/oportunidades/{opportunity}/propostas/{version}/enviar.
func Send(r *web.Request) *web.Response {
	firm, opp, prop, err := loadManagedProposal(r)
	if err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[SendInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := issueInTx(r, firm, opp.ID, prop.ID, input); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(versionPath(opp.ID, prop.ID))
}

func issueInTx(r *web.Request, firm models.Firm, oppID, id int64, input SendInput) error {
	actorID, today := models.CurrentUser(r).ID, crmproposals.Today(r)

	return db.Transaction(r, func(ctx context.Context) error {
		if err := lockOppAndProposal(ctx, firm.ID, oppID, id); err != nil {
			return err
		}
		opp, err := crmfunnel.FindOpportunity(ctx, firm.ID, oppID)
		if err != nil {
			return err
		}
		prop, err := crmproposals.Find(ctx, firm.ID, oppID, id)
		if err != nil {
			return err
		}

		return verifyAndIssue(ctx, firm, opp, prop, actorID, today, input)
	})
}

func lockOppAndProposal(ctx context.Context, firmID, oppID, id int64) error {
	if err := crmproposals.LockOpportunity(ctx, firmID, oppID); err != nil {
		return err
	}
	_, err := db.SelectOne[int64](ctx, "SELECT id FROM proposals WHERE firm_id = ? AND opportunity_id = ? AND id = ? FOR UPDATE", firmID, oppID, id)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}

	return err
}

func verifyAndIssue(ctx context.Context, firm models.Firm, opp models.Opportunity, prop models.Proposal, actorID int64, today date.Date, input SendInput) error {
	terms, err := crmproposals.DecryptTerms(ctx, prop.Terms)
	if err != nil {
		return err
	}
	review, err := crmproposals.BuildReview(ctx, firm, opp, prop.CreatedBy, terms)
	if err != nil {
		return err
	}
	if crmproposals.ReviewDigest(prop, opp, review) != input.Digest {
		return httperr.Field("proposal", "Os dados mudaram. Atualize a página e revise as condições antes de enviar.")
	}

	return crmproposals.Issue(ctx, prop, actorID, today, review, input.Confirmations, terms)
}

// Revise handles POST /erp/crm/oportunidades/{opportunity}/propostas/{version}/revisar.
func Revise(r *web.Request) *web.Response {
	firm, opp, prop, err := loadManagedProposal(r)
	if err != nil {
		return web.Fail(err)
	}
	newID, err := reviseInTx(r, firm.ID, opp.ID, prop.ID)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(versionPath(opp.ID, newID))
}

func reviseInTx(r *web.Request, firmID, oppID, id int64) (int64, error) {
	actorID := models.CurrentUser(r).ID
	var newID int64
	err := db.Transaction(r, func(ctx context.Context) error {
		var txErr error
		newID, txErr = createRevision(ctx, firmID, oppID, id, actorID)
		return txErr
	})

	return newID, err
}

func createRevision(ctx context.Context, firmID, oppID, id, actorID int64) (int64, error) {
	if err := crmproposals.LockOpportunity(ctx, firmID, oppID); err != nil {
		return 0, err
	}
	src, err := crmproposals.Find(ctx, firmID, oppID, id)
	if err != nil {
		return 0, err
	}
	terms, err := crmproposals.DecryptTerms(ctx, src.Terms)
	if err != nil {
		return 0, err
	}

	return crmproposals.CreateDraft(ctx, firmID, oppID, actorID, terms, &src)
}

// Accept handles POST /erp/crm/oportunidades/{opportunity}/propostas/{version}/aceitar.
func Accept(r *web.Request) *web.Response { return resolveProposal(r, true) }

// Reject handles POST /erp/crm/oportunidades/{opportunity}/propostas/{version}/recusar.
func Reject(r *web.Request) *web.Response { return resolveProposal(r, false) }

func resolveProposal(r *web.Request, accepted bool) *web.Response {
	_, opp, prop, err := loadManagedProposal(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := executeResolve(r, prop, accepted); err != nil {
		if errors.Is(err, sod.ErrRefused) {
			return web.Invalid("sod", err.Error())
		}
		return web.Fail(err)
	}

	return web.Redirect(versionPath(opp.ID, prop.ID))
}

func executeResolve(r *web.Request, prop models.Proposal, accepted bool) error {
	actorID := models.CurrentUser(r).ID
	if accepted {
		if err := sod.Enforce(r, prop.FirmID, actorID, &prop.CreatedBy, sod.ProposalApprove, "Proposal", prop.ID); err != nil {
			return err
		}
	}
	today := crmproposals.Today(r)
	if err := crmproposals.Expire(r, prop.FirmID, prop.OpportunityID, today); err != nil {
		return err
	}

	return db.Transaction(r, func(ctx context.Context) error {
		return crmproposals.Resolve(ctx, prop, actorID, today, accepted)
	})
}
