package signatures

import (
	"database/sql"
	"errors"
	"fmt"
	"net/http"
	"strconv"
	"strings"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/signing"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// Index serves GET /erp/juridico/assinaturas.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewSignatures()); err != nil {
		return web.Fail(err)
	}
	f, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}
	page, err := buildIndexPage(r, f)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildIndexPage(r *web.Request, f Filters) (pages.AssinaturasIndex, error) {
	firm := *tenancy.CurrentFirm(r)
	canManage := tenancy.Can(r, models.PermissionManageSignatures)
	views, err := signing.ViewsFor(r, firm.ID, canManage, maxRows)
	if err != nil {
		return pages.AssinaturasIndex{}, err
	}
	rows := buildRows(views, canManage)
	selected, events, err := loadSelectedEvents(r, firm.ID, rows, f.Request)
	if err != nil {
		return pages.AssinaturasIndex{}, err
	}
	docs, err := loadEligibleDocs(r, firm.ID, canManage)
	if err != nil {
		return pages.AssinaturasIndex{}, err
	}
	return pages.AssinaturasIndex{
		Firm: firm, Rows: rows, Selected: selected, Events: events, Documents: docs,
		Filters: pages.SignatureFilters{Request: f.Request}, CanManage: canManage, SigningEnabled: services.From(r).Signer != nil,
	}, nil
}

func buildRows(views []signing.RequestView, canManage bool) []pages.SignatureRequestRow {
	rows := make([]pages.SignatureRequestRow, 0, len(views))
	for _, v := range views {
		rows = append(rows, toRowDTO(v, canManage))
	}

	return rows
}

func toRowDTO(v signing.RequestView, canManage bool) pages.SignatureRequestRow {
	req := v.Request
	open := !req.IsTerminal()
	return pages.SignatureRequestRow{
		ID: req.ID, Status: req.Status, Revision: req.Revision, Provider: req.Provider,
		DocumentTitle: v.DocumentTitle, DocumentSHA256: req.PreSignSHA256,
		VaultVersionNumber: req.VaultVersionNumber, SentAt: optTimeStr(req.SentAt),
		SignedAt: optTimeStr(req.SignedAt), SignedSHA256: req.SignedSHA256,
		CreatedAt: req.CreatedAt.UTC().Format(time.RFC3339), Signers: v.Signers,
		CanSend: canManage && req.Status == models.SignatureStatusPending,
		CanConsult: canManage && req.Status == models.SignatureStatusSent,
		CanCancel: canManage && open,
	}
}

func optTimeStr(t *time.Time) *string {
	if t == nil {
		return nil
	}
	s := t.UTC().Format(time.RFC3339)

	return &s
}

func loadSelectedEvents(r *web.Request, firmID int64, rows []pages.SignatureRequestRow, reqID *int64) (*int64, []signing.EventView, error) {
	if reqID == nil {
		return nil, []signing.EventView{}, nil
	}
	for _, row := range rows {
		if row.ID == *reqID {
			events, err := signing.EventsFor(r, firmID, row.ID)
			return &row.ID, events, err
		}
	}

	return nil, []signing.EventView{}, nil
}

func loadEligibleDocs(r *web.Request, firmID int64, canManage bool) ([]signing.DocumentOption, error) {
	if !canManage {
		return []signing.DocumentOption{}, nil
	}

	return signing.EligibleDocuments(r, firmID)
}

// Store serves POST /erp/juridico/assinaturas.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageSignatures()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[StoreForm]()
	if err != nil {
		return web.Fail(err)
	}
	docID, signers, err := parseStoreInput(r, tenancy.FirmID(r), in)
	if err != nil {
		return web.Fail(err)
	}
	id, err := signing.Create(r, tenancy.FirmID(r), models.CurrentUser(r).ID, docID, signers)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(fmt.Sprintf("%s?request=%d", indexPath, id)).
		With("status", "Solicitação de assinatura criada.")
}

func parseStoreInput(r *web.Request, firmID int64, in StoreForm) (int64, []signing.NewSigner, error) {
	docID, err := strconv.ParseInt(strings.TrimSpace(in.VaultDocumentID), 10, 64)
	if err != nil || docID <= 0 {
		return 0, nil, httperr.Field("vault_document_id", "Selecione um documento.")
	}
	if err := ensureVisibleDocument(r, firmID, docID); err != nil {
		return 0, nil, err
	}
	signers, err := parseSignersLines(in.Signers)

	return docID, signers, err
}

func ensureVisibleDocument(r *web.Request, firmID, docID int64) error {
	doc, err := model.Query[models.VaultDocument]().
		WhereEq("firm_id", firmID).WhereEq("id", docID).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}
	if err != nil {
		return err
	}
	visible, err := vault.IsVisibleTo(r, &doc)
	if err != nil {
		return err
	}
	if !visible {
		return httperr.NotFound()
	}

	return nil
}

func parseSignersLines(raw string) ([]signing.NewSigner, error) {
	out := []signing.NewSigner{}
	for _, line := range strings.Split(raw, "\n") {
		trimmed := strings.TrimSpace(line)
		if trimmed == "" {
			continue
		}
		name, email, ok := strings.Cut(trimmed, "|")
		if !ok {
			return nil, httperr.Field("signers", "Use o formato: Nome | email@dominio.com.br, uma linha por signatário.")
		}
		out = append(out, signing.NewSigner{Name: strings.TrimSpace(name), Email: strings.TrimSpace(email)})
	}

	return out, nil
}

// Send serves POST /erp/juridico/assinaturas/{id}/envio.
func Send(r *web.Request) *web.Response {
	id, firmID, err := authorizeAndFindRequest(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[SendForm]()
	if err != nil {
		return web.Fail(err)
	}
	if err := executeSend(r, id, firmID, in); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(fmt.Sprintf("%s?request=%d", indexPath, id)).
		With("status", "Documento enviado para assinatura.")
}

func executeSend(r *web.Request, id, firmID int64, in SendForm) error {
	signer := services.From(r).Signer
	if signer == nil {
		return &web.Error{Status: http.StatusUnprocessableEntity, Message: "Assinatura não configurada. Peça à administração para configurar o provedor."}
	}
	rev, err := parseRevision(in.Revision)
	if err != nil {
		return err
	}
	appURL := services.From(r).Settings.Signatures.AppURL

	return signing.Send(r, firmID, models.CurrentUser(r).ID, id, rev, in.ConfirmedSHA256, signer, appURL)
}

// Consult serves POST /erp/juridico/assinaturas/{id}/consultar.
func Consult(r *web.Request) *web.Response {
	id, firmID, err := authorizeAndFindRequest(r)
	if err != nil {
		return web.Fail(err)
	}
	signer := services.From(r).Signer
	if signer == nil {
		return web.Fail(&web.Error{Status: http.StatusUnprocessableEntity, Message: "Assinatura não configurada."})
	}
	status, err := signing.Consult(r, firmID, id, signer)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(fmt.Sprintf("%s?request=%d", indexPath, id)).
		With("status", consultMessage(status))
}

func consultMessage(status string) string {
	switch status {
	case models.SignatureStatusSigned:
		return "Documento assinado. A versão assinada foi guardada no Cofre."
	case models.SignatureStatusRefused:
		return "Um signatário recusou a assinatura."
	case models.SignatureStatusFailed:
		return "A solicitação foi encerrada com falha."
	default:
		return "Ainda aguardando os signatários."
	}
}

// Cancel serves POST /erp/juridico/assinaturas/{id}/cancelamento.
func Cancel(r *web.Request) *web.Response {
	id, firmID, err := authorizeAndFindRequest(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[RevisionForm]()
	if err != nil {
		return web.Fail(err)
	}
	rev, err := parseRevision(in.Revision)
	if err != nil {
		return web.Fail(err)
	}
	if err := signing.Cancel(r, firmID, models.CurrentUser(r).ID, id, rev); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(fmt.Sprintf("%s?request=%d", indexPath, id)).
		With("status", "Solicitação cancelada.")
}

func authorizeAndFindRequest(r *web.Request) (int64, int64, error) {
	if err := auth.Authorize(r, policies.ManageSignatures()); err != nil {
		return 0, 0, err
	}
	id, err := r.PathInt("id")
	if err != nil || id <= 0 {
		return 0, 0, httperr.NotFound()
	}
	firmID := tenancy.FirmID(r)
	req, err := model.Query[models.SignatureRequest]().WhereEq("firm_id", firmID).WhereEq("id", id).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return 0, 0, httperr.NotFound()
	}
	if err == nil && req.VaultDocumentID != nil {
		err = ensureVisibleDocument(r, firmID, *req.VaultDocumentID)
	}

	return id, firmID, err
}

func parseRevision(raw string) (int64, error) {
	rev, err := strconv.ParseInt(strings.TrimSpace(raw), 10, 64)
	if err != nil {
		return 0, &web.Error{Status: http.StatusConflict, Message: "Recarregue a página e tente novamente."}
	}

	return rev, nil
}
