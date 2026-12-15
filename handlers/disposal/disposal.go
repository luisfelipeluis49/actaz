// Package disposal serves the ADM document retention & two-person disposal workflow.
package disposal

import (
	"context"
	"database/sql"
	"errors"
	"fmt"

	"go.laravel.com/auth"
	"go.laravel.com/date"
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
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

const disposalPath = "/adm/eliminacao-documentos"

// UpdatePolicyForm validates retention policy updates per document kind.
type UpdatePolicyForm struct {
	DocumentKind   string `json:"document_kind"`
	RetentionYears int32  `json:"retention_years"`
}

// Authorize checks disposal permission before validation.
func (UpdatePolicyForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.DisposeVaultDocuments())
}

// Rules validates policy inputs.
func (f *UpdatePolicyForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.DocumentKind, rule.Required.Message("Informe a categoria."), rule.Max(40).Message("Categoria inválida.")),
		rule.Field(&f.RetentionYears, rule.Required.Message("Informe o prazo em anos.")),
	)
}

// RequestDisposalForm validates creating a disposal approval request.
type RequestDisposalForm struct {
	DocumentIDs []int64 `json:"document_ids"`
	Reason      string  `json:"reason"`
}

// Authorize checks disposal permission before validation.
func (RequestDisposalForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.DisposeVaultDocuments())
}

// Rules validates disposal request fields.
func (f *RequestDisposalForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.DocumentIDs, rule.Required.Message("Selecione ao menos um documento para eliminação.")),
		rule.Field(&f.Reason, rule.Required.Message("Informe a justificativa para a eliminação."), rule.Max(500).Message("Use até 500 caracteres.")),
	)
}

// DecideDisposalForm validates approving or rejecting a disposal request.
type DecideDisposalForm struct {
	ExpectedRevision *int64  `json:"expected_revision"`
	DecisionNote     *string `json:"decision_note"`
}

// Authorize checks disposal permission before validation.
func (DecideDisposalForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.DisposeVaultDocuments())
}

// Rules validates decision fields.
func (f *DecideDisposalForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.DecisionNote, rule.Max(500).Message("Use até 500 caracteres.")),
	)
}

// Index renders the firm's document disposal queue, policies, requests, and immutable terms.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.DisposeVaultDocuments()); err != nil {
		return web.Fail(err)
	}
	page, err := buildIndexPage(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildIndexPage(r *web.Request) (pages.DocumentDisposal, error) {
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	today := date.Of(date.Now(r).In(zone.Location))
	due, err := vault.ListDueDocuments(r, firmID, userID, today)
	if err != nil {
		return pages.DocumentDisposal{}, err
	}
	pols, err := vault.FirmPolicies(r, firmID)
	if err != nil {
		return pages.DocumentDisposal{}, err
	}

	return assembleDisposalPage(r, firmID, userID, due, pols)
}

func assembleDisposalPage(r *web.Request, firmID, userID int64, due []vault.DueDocumentItem, pols []vault.RetentionPolicyRow) (pages.DocumentDisposal, error) {
	names, err := memberNameMap(r, firmID)
	if err != nil {
		return pages.DocumentDisposal{}, err
	}
	requests, err := loadRequests(r, firmID, userID, names)
	if err != nil {
		return pages.DocumentDisposal{}, err
	}
	terms, err := loadTerms(r, firmID, names)
	if err != nil {
		return pages.DocumentDisposal{}, err
	}

	return pages.DocumentDisposal{
		Firm: *tenancy.CurrentFirm(r), DueDocuments: due, Requests: requests, Terms: terms, Policies: pols,
	}, nil
}

func loadRequests(ctx context.Context, firmID, userID int64, names map[int64]string) ([]pages.DisposalRequestView, error) {
	raw, err := model.Query[models.VaultDisposalRequest]().WhereEq("firm_id", firmID).OrderByDesc("id").Limit(50).Get(ctx)
	if err != nil {
		return nil, err
	}
	out := make([]pages.DisposalRequestView, 0, len(raw))
	for _, req := range raw {
		view, err := buildRequestView(ctx, firmID, userID, names, req)
		if err != nil {
			return nil, err
		}
		out = append(out, view)
	}

	return out, nil
}

func buildRequestView(ctx context.Context, firmID, userID int64, names map[int64]string, req models.VaultDisposalRequest) (pages.DisposalRequestView, error) {
	items, err := db.Select[pages.DisposalRequestItemView](ctx,
		"SELECT document_id, sha256 FROM vault_disposal_request_items WHERE firm_id = ? AND disposal_request_id = ? ORDER BY document_id ASC",
		firmID, req.ID)
	if err != nil {
		return pages.DisposalRequestView{}, err
	}
	if items == nil {
		items = []pages.DisposalRequestItemView{}
	}

	return mapRequestView(userID, names, req, items), nil
}

func mapRequestView(userID int64, names map[int64]string, req models.VaultDisposalRequest, items []pages.DisposalRequestItemView) pages.DisposalRequestView {
	var note *string
	if req.DecisionNoteEncrypted != nil {
		s := req.DecisionNoteEncrypted.Value
		note = &s
	}
	canDecide := req.Status == "pending" && (req.RequestedByID == nil || *req.RequestedByID != userID)

	return pages.DisposalRequestView{
		ID: req.ID, Status: req.Status, Reason: req.ReasonEncrypted.Value,
		RequestedByName: resolveActorName(names, req.RequestedByID, req.RequestedByPseudonym),
		DecidedByName:   resolveActorName(names, req.DecidedByID, req.DecidedByPseudonym),
		DecisionNote:    note, DecidedAt: req.DecidedAt, Revision: req.Revision,
		CanDecide: canDecide, CreatedAt: req.CreatedAt, Items: items,
	}
}

func loadTerms(ctx context.Context, firmID int64, names map[int64]string) ([]pages.DisposalTermView, error) {
	raw, err := model.Query[models.VaultDisposalTerm]().WhereEq("firm_id", firmID).OrderByDesc("id").Limit(50).Get(ctx)
	if err != nil {
		return nil, err
	}
	out := make([]pages.DisposalTermView, 0, len(raw))
	for _, term := range raw {
		out = append(out, mapTermView(names, term))
	}

	return out, nil
}

func mapTermView(names map[int64]string, term models.VaultDisposalTerm) pages.DisposalTermView {
	items := term.ItemsJSON.V
	if items == nil {
		items = []models.DisposalTermItem{}
	}

	return pages.DisposalTermView{
		ID: term.ID, DisposalRequestID: term.DisposalRequestID,
		RequestedByName: resolveActorName(names, term.RequestedByID, term.RequestedByPseudonym),
		ApprovedByName:  resolveActorName(names, term.ApprovedByID, term.ApprovedByPseudonym),
		Reason:          term.ReasonEncrypted.Value, Items: items, DisposedAt: term.DisposedAt,
	}
}

// UpdatePolicy sets a firm retention period above the legal floor.
func UpdatePolicy(r *web.Request) *web.Response {
	form, err := r.Validate[UpdatePolicyForm]()
	if err != nil {
		return web.Fail(err)
	}
	if err := vault.UpsertRetentionPolicy(r, tenancy.FirmID(r), models.CurrentUser(r).ID, form.DocumentKind, form.RetentionYears); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(disposalPath).With("status", "Prazo de retenção da categoria atualizado.")
}

// StoreRequest creates a pending disposal request for eligible documents.
func StoreRequest(r *web.Request) *web.Response {
	form, err := r.Validate[RequestDisposalForm]()
	if err != nil {
		return web.Fail(err)
	}
	reqID, err := vault.RequestDisposal(r, tenancy.FirmID(r), models.CurrentUser(r).ID, form.DocumentIDs, form.Reason)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(disposalPath).With("status", fmt.Sprintf("Solicitação de eliminação #%d registrada para aprovação.", reqID))
}

// Approve approves a pending disposal request under two-person SoD and executes erasure.
func Approve(r *web.Request) *web.Response {
	form, err := r.Validate[DecideDisposalForm]()
	if err != nil {
		return web.Fail(err)
	}
	rev, id, err := resolveDecisionTarget(r, form)
	if err != nil {
		return web.Fail(err)
	}
	termID, err := vault.ApproveDisposal(r, tenancy.FirmID(r), id, models.CurrentUser(r).ID, rev, form.DecisionNote)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(disposalPath).With("status", fmt.Sprintf("Eliminação aprovada e executada. Termo #%d gravado.", termID))
}

// Reject rejects a pending disposal request.
func Reject(r *web.Request) *web.Response {
	form, err := r.Validate[DecideDisposalForm]()
	if err != nil {
		return web.Fail(err)
	}
	rev, id, err := resolveDecisionTarget(r, form)
	if err != nil {
		return web.Fail(err)
	}
	if err := vault.RejectDisposal(r, tenancy.FirmID(r), id, models.CurrentUser(r).ID, rev, form.DecisionNote); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(disposalPath).With("status", "Solicitação de eliminação recusada.")
}

func resolveDecisionTarget(r *web.Request, form DecideDisposalForm) (int64, int64, error) {
	if form.ExpectedRevision == nil {
		return 0, 0, httperr.Field("expected_revision", "Recarregue a página e tente novamente.")
	}
	id, err := r.PathInt("id")
	if err != nil {
		return 0, 0, httperr.NotFound()
	}

	return *form.ExpectedRevision, id, nil
}

func memberNameMap(ctx context.Context, firmID int64) (map[int64]string, error) {
	members, err := team.Members(ctx, firmID)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return nil, err
	}
	names := make(map[int64]string, len(members))
	for _, m := range members {
		names[m.ID] = m.Name
	}

	return names, nil
}

func resolveActorName(names map[int64]string, id *int64, pseudonym *string) *string {
	if id != nil {
		if name, ok := names[*id]; ok {
			return &name
		}
	}

	return pseudonym
}
