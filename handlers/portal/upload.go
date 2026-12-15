package portal

import (
	"database/sql"
	"errors"
	"fmt"
	"io"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/services/portal"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// UploadDocumentInput validates POST /portal/solicitacoes/{id}/upload.
type UploadDocumentInput struct {
	File *web.Upload `json:"file"`
}

// Authorize allows any authenticated portal client; handler checks ownership.
func (UploadDocumentInput) Authorize(*web.Request) error { return nil }

// Rules validates the uploaded file.
func (u *UploadDocumentInput) Rules() validation.Rules {
	return validation.For(u, rule.Field(&u.File, rule.Required.Message("Anexe o arquivo do documento.")))
}

// UploadDocument handles POST /portal/solicitacoes/{id}/upload.
func UploadDocument(r *web.Request) *web.Response {
	client := currentClient(r)
	reqID, err := r.PathInt("id")
	if err != nil {
		return web.Fail(err)
	}
	req, lc, err := findOpenPortalRequirement(r, client, reqID)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[UploadDocumentInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := processPortalUpload(r, client, &req, lc, in.File); err != nil {
		return web.Fail(err)
	}
	return web.Redirect(fmt.Sprintf("/portal/processos/%d", lc.ID)).With("status", "Documento enviado com sucesso.")
}

func findOpenPortalRequirement(r *web.Request, client *portal.AuthenticatedClient, reqID int64) (models.DocumentRequirement, models.LegalCase, error) {
	req, err := model.Query[models.DocumentRequirement]().
		WhereEq("firm_id", client.Firm.ID).WhereEq("id", reqID).
		WhereEq("contact_id", client.Contact.ID).WhereEq("portal_requested", true).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return models.DocumentRequirement{}, models.LegalCase{}, httperr.NotFound()
	}
	if err != nil {
		return models.DocumentRequirement{}, models.LegalCase{}, err
	}
	lc, err := findPortalCase(r, client, req.LegalCaseID)
	if err != nil {
		return models.DocumentRequirement{}, models.LegalCase{}, err
	}
	if !canUploadStatus(req.Status) {
		return models.DocumentRequirement{}, models.LegalCase{}, httperr.Field("file", "Esta solicitação já foi recebida ou validada.")
	}
	return req, lc, nil
}

func processPortalUpload(r *web.Request, client *portal.AuthenticatedClient, req *models.DocumentRequirement, lc models.LegalCase, file *web.Upload) error {
	bytes, err := readPortalUploadBytes(file)
	if err != nil {
		return err
	}
	label, err := crypt.DecryptString(r, req.LabelEncrypted)
	if err != nil {
		return err
	}
	doc, err := vault.StoreBytes(r, client.Firm.ID, vault.NewDocument{
		Title: "Portal — " + label, Kind: "other", LegalCaseID: &lc.ID, ContactID: &client.Contact.ID,
	}, bytes)
	if err != nil {
		return err
	}
	if err := model.Update(r, req, db.Values{"vault_document_id": doc.ID, "status": "recebido"}); err != nil {
		return err
	}
	return recordUploadCaptureAndAudit(r, client, req.ID, lc.ID, doc.ID, label)
}

func recordUploadCaptureAndAudit(r *web.Request, client *portal.AuthenticatedClient, reqID, caseID, docID int64, label string) error {
	ip, ua := reqMeta(r)
	email := ""
	if client.Contact.Email != nil {
		email = *client.Contact.Email
	}
	_, err := crmcapture.Capture(r, client.Firm.ID, crmcapture.ClientPortal, crmcapture.Sender{
		ContactID: &client.Contact.ID, Name: client.Contact.Name, Email: email, EmailVerified: email != "",
		IPAddress: *ip, UserAgent: strVal(ua),
	}, crmcapture.Payload{
		EntryPoint: fmt.Sprintf("portal_request:%d", reqID), ExternalID: fmt.Sprintf("portal_upload:%d:%d", reqID, docID),
		Subject: "Documento enviado no portal: " + label, InteractionKind: "documentos",
		PortalRequirementID: &reqID, NeedsHumanReply: true,
	})
	if err != nil {
		return err
	}
	return portal.RecordAudit(r, client.Firm.ID, &client.Contact.ID, &caseID, nil, "portal.document.uploaded",
		ip, ua, map[string]any{"requirement_id": reqID, "vault_document_id": docID})
}

func readPortalUploadBytes(file *web.Upload) ([]byte, error) {
	if file.Size > vault.MaxDocumentBytes {
		return nil, httperr.Field("file", "O documento deve ter até 10 MB.")
	}
	opened, err := file.Open()
	if err != nil {
		return nil, err
	}
	defer func() { _ = opened.Close() }()
	data, err := io.ReadAll(io.LimitReader(opened, vault.MaxDocumentBytes+1))
	if err != nil {
		return nil, err
	}
	if int64(len(data)) > vault.MaxDocumentBytes {
		return nil, httperr.Field("file", "O documento deve ter até 10 MB.")
	}
	return data, nil
}

func toCaseSummary(c models.LegalCase, summary *string, open int64) pages.PortalCaseSummary {
	return pages.PortalCaseSummary{
		ID: c.ID, Title: c.Title, CaseNumber: c.CaseNumber, Status: c.Status,
		StatusLabel: caseStatusLabel(c.Status), Court: c.Court,
		PortalStatusSummary: summary, OpenRequestsCount: open,
	}
}

func toReqView(r *web.Request, req models.DocumentRequirement) (pages.PortalDocumentRequestView, error) {
	label, err := crypt.DecryptString(r, req.LabelEncrypted)
	if err != nil {
		return pages.PortalDocumentRequestView{}, err
	}
	instr, err := decryptOpt(r, req.PortalInstructionEncrypted)
	if err != nil {
		return pages.PortalDocumentRequestView{}, err
	}
	msg, err := reqClientMessage(r, req)
	if err != nil {
		return pages.PortalDocumentRequestView{}, err
	}
	return pages.PortalDocumentRequestView{
		ID: req.ID, Label: label, ExpectedKindLabel: req.ExpectedKind, Instruction: instr,
		DueOn: toDatePtr(req.PortalDueOn), StatusLabel: reqStatusLabel(req.Status),
		ClientMessage: msg, CanUpload: canUploadStatus(req.Status),
	}, nil
}

func reqClientMessage(r *web.Request, req models.DocumentRequirement) (*string, error) {
	if req.Status != "requer_atencao" && req.Status != "recusado" {
		return nil, nil
	}
	return decryptOpt(r, req.PortalClientMessageEncrypted)
}

func decryptOpt(r *web.Request, val *string) (*string, error) {
	if val == nil {
		return nil, nil
	}
	plain, err := crypt.DecryptString(r, *val)
	return &plain, err
}

func canUploadStatus(s string) bool {
	return s == "pendente" || s == "requer_atencao" || s == "recusado"
}

func strVal(s *string) string {
	if s == nil {
		return ""
	}
	return *s
}

func toDatePtr(t any) *date.Date { return nil }

func caseStatusLabel(s string) string {
	switch s {
	case "suspended":
		return "Suspenso"
	case "closed":
		return "Encerrado"
	case "archived":
		return "Arquivado"
	default:
		return "Em andamento"
	}
}

func deadlineKindLabel(k string) string {
	if k == "substantive" {
		return "Prazo material"
	}
	return "Prazo processual"
}

func deadlineStatusLabel(done bool) string {
	if done {
		return "Concluído"
	}
	return "Em aberto"
}

func reqStatusLabel(s string) string {
	switch s {
	case "recebido":
		return "Recebido"
	case "em_validacao":
		return "Em análise"
	case "validado":
		return "Validado"
	case "requer_atencao", "recusado":
		return "Precisa de ajuste"
	default:
		return "Pendente"
	}
}
