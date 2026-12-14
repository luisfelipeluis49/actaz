// Package domicilio implements HTTP handlers for Jurídico > Domicílio Judicial
// Eletrônico (#82, ADR 0020): client company onboarding, J1 checklist,
// representatives, encrypted credentials, listing metadata and Abrir Teor (J3).
package domicilio

import (
	"context"
	"database/sql"
	"errors"
	"strconv"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const (
	indexPath    = "/erp/juridico/domicilio"
	sealedNumber = "Processo em segredo de justiça"
)

func clientPath(id int64) string { return indexPath + "/" + strconv.FormatInt(id, 10) }
func communicationPath(id int64) string {
	return indexPath + "/comunicacoes/" + strconv.FormatInt(id, 10)
}

func refuse(field, message string) error {
	var errs validation.Errors
	errs.Add(field, message)

	return &web.InputError{Fields: errs}
}

func logAdmin(ctx context.Context, client *models.DomicilioClient, userID int64, action string, meta map[string]any) error {
	meta["contact_id"] = client.ContactID
	id := client.ID
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &client.FirmID, UserID: &userID, Action: svc.AdminPrefix + action,
		SubjectType: models.DomicilioSubjectClient, SubjectID: &id, Metadata: meta,
	})

	return err
}

func requireManageClient(r *web.Request) (*models.DomicilioClient, error) {
	if err := auth.Authorize(r, policies.ManageDomicilios()); err != nil {
		return nil, err
	}
	id, err := r.PathInt("id")
	if err != nil {
		return nil, err
	}

	return models.FindDomicilioClientForFirm(r, tenancy.FirmID(r), id)
}

func communicationRows(ctx context.Context, userID, firmID int64, clientID *int64, canManage bool) ([]pages.DomicilioCommunicationRow, error) {
	comms, err := svc.VisibleCommunications(ctx, userID, firmID, clientID)
	if err != nil || len(comms) == 0 {
		return []pages.DomicilioCommunicationRow{}, err
	}
	clients, cases, dls, err := loadRowMaps(ctx, userID, firmID, comms)
	if err != nil {
		return nil, err
	}

	return buildCommRows(comms, clients, cases, dls, canManage), nil
}

func loadRowMaps(ctx context.Context, userID, firmID int64, comms []models.DomicilioCommunication) (map[int64]string, map[int64]models.LegalCase, map[int64]date.Date, error) {
	clients, err := clientNameMap(ctx, firmID)
	if err != nil {
		return nil, nil, nil, err
	}
	cases, err := visibleCaseMap(ctx, userID, firmID, commCaseIDs(comms))
	if err != nil {
		return nil, nil, nil, err
	}
	dls, err := fatalDateMap(ctx, firmID, commDeadlineIDs(comms))

	return clients, cases, dls, err
}

func buildCommRows(comms []models.DomicilioCommunication, clients map[int64]string, cases map[int64]models.LegalCase, dls map[int64]date.Date, canManage bool) []pages.DomicilioCommunicationRow {
	rows := make([]pages.DomicilioCommunicationRow, 0, len(comms))
	for i := range comms {
		rows = append(rows, toCommRow(&comms[i], clients, cases, dls, canManage))
	}

	return rows
}

func toCommRow(c *models.DomicilioCommunication, clients map[int64]string, cases map[int64]models.LegalCase, dls map[int64]date.Date, canManage bool) pages.DomicilioCommunicationRow {
	casePtr, caseTitle, fatal := rowCaseAndDeadline(c, cases, dls)

	return pages.DomicilioCommunicationRow{
		ID: c.ID, ClientID: c.DomicilioClientID, ClientName: clients[c.DomicilioClientID],
		LegalCaseID: c.LegalCaseID, CaseTitle: caseTitle, CaseNumber: displayCaseNumber(c, casePtr, canManage),
		CommunicationType: c.CommunicationType, TypeLabel: models.DomicilioTypeLabel(c.CommunicationType),
		CourtName: c.CourtName, CourtUnit: c.CourtUnit, SentOn: c.SentOn, CienciaDueOn: c.CienciaDueOn,
		PortalStatus: c.PortalStatus, Outcome: c.Outcome, AlertKind: c.AlertKind,
		SuggestedTaskDueOn: c.SuggestedTaskDueOn, TaskID: c.TaskID, DeadlineID: c.DeadlineID,
		FatalDeadline: fatal, OpenedAt: c.OpenedAt,
	}
}

func rowCaseAndDeadline(c *models.DomicilioCommunication, cases map[int64]models.LegalCase, dls map[int64]date.Date) (*models.LegalCase, *string, *date.Date) {
	var casePtr *models.LegalCase
	var caseTitle *string
	if c.LegalCaseID != nil {
		if lc, ok := cases[*c.LegalCaseID]; ok {
			casePtr = &lc
			t := legalcase.TextOf(&lc).Title
			caseTitle = &t
		}
	}
	var fatal *date.Date
	if c.DeadlineID != nil {
		if d, ok := dls[*c.DeadlineID]; ok {
			fatal = &d
		}
	}

	return casePtr, caseTitle, fatal
}

func displayCaseNumber(c *models.DomicilioCommunication, lc *models.LegalCase, canManage bool) string {
	if lc != nil {
		if num := legalcase.TextOf(lc).CaseNumber; num != nil {
			return *num
		}
		return ""
	}
	if c.SealedAtSource && !canManage {
		return sealedNumber
	}
	proc := c.ProcessNumber()
	if parsed, err := cnj.Parse(proc); err == nil {
		return parsed.String()
	}

	return proc
}

func clientNameMap(ctx context.Context, firmID int64) (map[int64]string, error) {
	rows, err := model.Query[models.DomicilioClient]().WhereEq("firm_id", firmID).Get(ctx)
	if err != nil {
		return nil, err
	}
	out := make(map[int64]string, len(rows))
	for _, r := range rows {
		out[r.ID] = r.LegalName
	}

	return out, nil
}

func visibleCaseMap(ctx context.Context, userID, firmID int64, ids []int64) (map[int64]models.LegalCase, error) {
	out := map[int64]models.LegalCase{}
	viewer, err := legalcase.ViewerFor(ctx, userID, firmID)
	if len(ids) == 0 || err != nil || viewer.FirmID == 0 {
		return out, err
	}
	sqlIDs, args := viewer.VisibleCaseIDs(ctx)
	rows, err := model.Query[models.LegalCase]().WhereEq("firm_id", firmID).WhereIn("id", ids).
		WhereRaw("id IN ("+sqlIDs+")", args...).Get(ctx)
	for _, r := range rows {
		out[r.ID] = r
	}

	return out, err
}

func fatalDateMap(ctx context.Context, firmID int64, ids []int64) (map[int64]date.Date, error) {
	if len(ids) == 0 {
		return map[int64]date.Date{}, nil
	}
	rows, err := model.Query[models.Deadline]().WhereEq("firm_id", firmID).WhereIn("id", ids).Get(ctx)
	if err != nil {
		return nil, err
	}
	out := make(map[int64]date.Date, len(rows))
	for _, r := range rows {
		out[r.ID] = r.FatalDeadline
	}

	return out, nil
}

func commCaseIDs(comms []models.DomicilioCommunication) []int64 {
	var ids []int64
	for i := range comms {
		if comms[i].LegalCaseID != nil {
			ids = append(ids, *comms[i].LegalCaseID)
		}
	}

	return ids
}

func commDeadlineIDs(comms []models.DomicilioCommunication) []int64 {
	var ids []int64
	for i := range comms {
		if comms[i].DeadlineID != nil {
			ids = append(ids, *comms[i].DeadlineID)
		}
	}

	return ids
}

func openBlockers(r *web.Request, user *models.User, client *models.DomicilioClient, comm *models.DomicilioCommunication) ([]string, error) {
	blockers := []string{}
	if auth.Authorize(r, policies.OpenDomicilioCommunication(comm)) != nil {
		blockers = append(blockers, "Seu perfil não pode abrir comunicações do Domicílio.")
	}
	if comm.OpenedAt != nil {
		blockers = append(blockers, "A comunicação já foi aberta.")
	}
	if comm.IsCancelled() {
		blockers = append(blockers, "O tribunal cancelou a comunicação.")
	}

	return appendSetupBlockers(r, user.ID, client, comm, blockers)
}

func appendSetupBlockers(ctx context.Context, userID int64, client *models.DomicilioClient, comm *models.DomicilioCommunication, blockers []string) ([]string, error) {
	if !client.ChecklistComplete() {
		blockers = append(blockers, "A autorização da empresa (checklist) não está completa.")
	}
	if comm.LegalCaseID == nil {
		blockers = append(blockers, "Vincule a comunicação a um processo: o prazo é criado no momento da abertura.")
	}

	return appendCredentialBlockers(ctx, userID, client.FirmID, client.ID, blockers)
}

func appendCredentialBlockers(ctx context.Context, userID, firmID, clientID int64, blockers []string) ([]string, error) {
	rep, err := models.RepresentativeForUser(ctx, firmID, clientID, userID)
	if err != nil {
		return nil, err
	}
	if rep == nil {
		blockers = append(blockers, "Você não está cadastrado como representante desta empresa no Domicílio.")
	}
	cred, err := models.CredentialForClient(ctx, firmID, clientID)
	if err == nil && cred == nil {
		blockers = append(blockers, "A empresa ainda não tem credenciais da API cadastradas.")
	}

	return blockers, err
}

func hardDeleteCredentials(ctx context.Context, client *models.DomicilioClient) (int64, error) {
	res, err := db.Exec(ctx, "DELETE FROM domicilio_credentials WHERE domicilio_client_id = ? AND firm_id = ?", client.ID, client.FirmID)
	if err != nil {
		return 0, err
	}
	deleted, err := res.RowsAffected()
	if err != nil {
		return 0, err
	}
	if client.MonitoringEnabled {
		now := date.Now(ctx)
		if err := model.Update(ctx, client, db.Values{"monitoring_enabled": false, "monitoring_changed_at": &now}); err != nil {
			return deleted, err
		}
	}

	return deleted, nil
}

func findDeadline(ctx context.Context, firmID int64, id *int64) (*models.Deadline, error) {
	if id == nil {
		return nil, nil
	}
	found, err := model.Query[models.Deadline]().WhereEq("id", *id).WhereEq("firm_id", firmID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &found, err
}
