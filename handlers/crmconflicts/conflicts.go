// Package crmconflicts serves opposing-party management, conflict screening and
// conflict clearances on CRM opportunities.
package crmconflicts

import (
	"context"
	"database/sql"
	"errors"
	"net/http"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmconflicts"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/brdocuments"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const reopenMessage = "Reabra a oportunidade antes de alterar as partes contrárias."

// PartyInput validates adding an opposing party to an opportunity.
type PartyInput struct {
	PartyName string  `json:"party_name"`
	Document  *string `json:"document"`
}

// Authorize ensures the request is authenticated before field validation.
func (PartyInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules validates party_name and optional document length.
func (f *PartyInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.PartyName, rule.Required.Message("Informe o nome da parte contrária."), rule.Max(255).Message("Use até :max caracteres.")),
		rule.Field(&f.Document, rule.Max(24).Message("Informe um CPF ou CNPJ válido.")),
	)
}

// Index handles GET /erp/crm/funil/oportunidades/{id}/partes-contrarias.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageConflicts()); err != nil {
		return web.Fail(err)
	}
	opp, err := findOpportunity(r, tenancy.FirmID(r))
	if err != nil {
		return web.Fail(err)
	}

	return respondState(r, opp, nil)
}

// Store handles POST /erp/crm/funil/oportunidades/{id}/partes-contrarias.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageConflicts()); err != nil {
		return web.Fail(err)
	}

	return inFunnelTx(r, storeParty)
}

// Destroy handles DELETE /erp/crm/funil/oportunidades/{id}/partes-contrarias/{party_id}.
func Destroy(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageConflicts()); err != nil {
		return web.Fail(err)
	}

	return inFunnelTx(r, destroyParty)
}

// Check handles POST /erp/crm/funil/oportunidades/{id}/verificacoes-de-conflito.
func Check(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageConflicts()); err != nil {
		return web.Fail(err)
	}

	return inFunnelTx(r, checkOpportunity)
}

func inFunnelTx(r *web.Request, fn func(context.Context, *web.Request, int64, int64) (*web.Response, error)) *web.Response {
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	firmID := tenancy.FirmID(r)
	var resp *web.Response
	err = db.Transaction(r, func(ctx context.Context) error {
		if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
			return err
		}
		resp, err = fn(ctx, r, firmID, id)
		return err
	})
	if err != nil {
		return web.Fail(err)
	}
	return resp
}

func storeParty(ctx context.Context, r *web.Request, firmID, id int64) (*web.Response, error) {
	opp, err := crmfunnel.FindOpportunity(ctx, firmID, id)
	if err != nil {
		return nil, err
	}
	if opp.Status != models.OpportunityOpen {
		return jsonResponse(http.StatusConflict, map[string]any{"message": reopenMessage}), nil
	}
	if err := insertParty(ctx, r, firmID, id); err != nil {
		return nil, err
	}

	return checkedState(ctx, opp, models.CurrentUser(r).ID)
}

func insertParty(ctx context.Context, r *web.Request, firmID, oppID int64) error {
	input, err := r.Validate[PartyInput]()
	if err != nil {
		return err
	}
	name := strings.TrimSpace(input.PartyName)
	nameKey := crmconflicts.NormalizeName(name)
	if nameKey == "" {
		return httperr.Field("party_name", "Informe um nome além do tipo de empresa.")
	}
	doc, idx, err := sealPartyDocument(ctx, firmID, input.Document)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, `INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
		VALUES (?, ?, ?, ?, ?, ?)`, firmID, oppID, name, nameKey, doc, idx)

	return err
}

func sealPartyDocument(ctx context.Context, firmID int64, raw *string) (*string, *string, error) {
	if raw == nil || strings.TrimSpace(*raw) == "" {
		return nil, nil, nil
	}
	digits, ok := brdocuments.ParseCPFOrCNPJ(*raw)
	if !ok {
		return nil, nil, httperr.Field("document", "Informe um CPF ou CNPJ válido.")
	}
	enc, err := crypt.From(ctx)
	if err != nil {
		return nil, nil, err
	}
	sealed, err := crypt.NewEncrypted(digits).Encrypt(enc)
	if err != nil {
		return nil, nil, err
	}
	idx, err := crmconflicts.DocumentIndex(ctx, firmID, digits)

	return &sealed, &idx, err
}

func destroyParty(ctx context.Context, r *web.Request, firmID, id int64) (*web.Response, error) {
	opp, err := crmfunnel.FindOpportunity(ctx, firmID, id)
	if err != nil {
		return nil, err
	}
	if opp.Status != models.OpportunityOpen {
		return jsonResponse(http.StatusConflict, map[string]any{"message": reopenMessage}), nil
	}
	if err := deletePartyRow(ctx, r, firmID, id); err != nil {
		return nil, err
	}

	return checkedState(ctx, opp, models.CurrentUser(r).ID)
}

func deletePartyRow(ctx context.Context, r *web.Request, firmID, oppID int64) error {
	partyID, err := r.PathInt("party_id")
	if err != nil {
		return httperr.NotFound()
	}
	res, err := db.Exec(ctx, `DELETE FROM opportunity_opposing_parties WHERE firm_id = ? AND opportunity_id = ? AND id = ?`, firmID, oppID, partyID)
	if err != nil {
		return err
	}
	if n, _ := res.RowsAffected(); n == 0 {
		return httperr.NotFound()
	}

	return nil
}

func checkOpportunity(ctx context.Context, r *web.Request, firmID, id int64) (*web.Response, error) {
	opp, err := crmfunnel.FindOpportunity(ctx, firmID, id)
	if err != nil {
		return nil, err
	}

	return checkedState(ctx, opp, models.CurrentUser(r).ID)
}

func findOpportunity(r *web.Request, firmID int64) (models.Opportunity, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.Opportunity{}, httperr.NotFound()
	}

	return crmfunnel.FindOpportunity(r, firmID, id)
}

func checkedState(ctx context.Context, opp models.Opportunity, actorID int64) (*web.Response, error) {
	scr, err := crmconflicts.Screen(ctx, opp, actorID, false)
	if err != nil {
		return nil, err
	}

	return reportState(ctx, opp, actorID, scr.Report)
}

func reportState(ctx context.Context, opp models.Opportunity, actorID int64, report crmconflicts.Report) (*web.Response, error) {
	if err := report.RecordDisclosures(ctx, opp.FirmID, actorID); err != nil {
		return nil, err
	}

	return respondState(ctx, opp, &report), nil
}

func respondState(ctx context.Context, opp models.Opportunity, report *crmconflicts.Report) *web.Response {
	parties, err := crmconflicts.Parties(ctx, opp.FirmID, opp.ID)
	if err != nil {
		return web.Fail(err)
	}

	return jsonResponse(http.StatusOK, map[string]any{
		"parties":  parties,
		"report":   report,
		"editable": opp.Status == models.OpportunityOpen,
	})
}

func jsonResponse(status int, body any) *web.Response {
	return web.JSON(body).WithStatus(status).WithHeader("Cache-Control", "private, no-store")
}

// isNoRows distinguishes missing rows from driver errors.
func isNoRows(err error) bool { return errors.Is(err, sql.ErrNoRows) }
