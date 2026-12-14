package domicilio

import (
	"context"
	"sort"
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
	"github.com/luisfelipeluis49/actaz/services"
	svc "github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// LinkCommunicationForm binds case + optional DJEN publication linking.
type LinkCommunicationForm struct {
	LegalCaseID       *int64 `json:"legal_case_id"`
	DJENPublicationID *int64 `json:"djen_publication_id"`
}

// Authorize checks ViewDomicilios first; handler checks work on the visible row.
func (LinkCommunicationForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ViewDomicilios())
}

// Rules validates case link fields.
func (f *LinkCommunicationForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.LegalCaseID, rule.Required.Message("Selecione o processo.")))
}

// OpeningForm binds Abrir Teor confirmation.
type OpeningForm struct {
	Confirmed bool `json:"confirmed"`
}

// Authorize enforces view/open permission first.
func (OpeningForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ViewDomicilios())
}

// ShowCommunication renders Erp/Law/Domicilio/Communication.
func ShowCommunication(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewDomicilios()); err != nil {
		return web.Fail(err)
	}
	comm, err := visibleCommFromPath(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := auth.Authorize(r, policies.ViewDomicilioCommunication(comm)); err != nil {
		return web.Fail(err)
	}
	page, err := buildCommunicationPage(r, comm)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func visibleCommFromPath(r *web.Request) (*models.DomicilioCommunication, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return nil, err
	}

	return svc.FindVisibleCommunication(r, models.CurrentUser(r).ID, tenancy.FirmID(r), id)
}

func buildCommunicationPage(r *web.Request, comm *models.DomicilioCommunication) (pages.DomicilioCommunication, error) {
	firmID, user := tenancy.FirmID(r), models.CurrentUser(r)
	client, err := models.FindDomicilioClientForFirm(r, firmID, comm.DomicilioClientID)
	if err != nil {
		return pages.DomicilioCommunication{}, err
	}
	lc, err := recordLinkedCaseView(r, comm, user.ID, firmID)
	if err != nil {
		return pages.DomicilioCommunication{}, err
	}

	return assembleCommPage(r, user, client, comm, lc)
}

func recordLinkedCaseView(ctx context.Context, comm *models.DomicilioCommunication, userID, firmID int64) (*models.LegalCase, error) {
	if comm.LegalCaseID == nil {
		return nil, nil
	}
	visible, err := legalcase.CanViewID(ctx, userID, firmID, comm.LegalCaseID)
	if err != nil {
		return nil, err
	}
	if !visible {
		return nil, auth.DenyAsNotFound()
	}
	lc, err := svc.LinkedCase(ctx, comm)
	if err != nil || lc == nil {
		return lc, err
	}

	return lc, legalcase.RecordView(ctx, lc, userID, legalcase.SurfaceDomicilioCommunication)
}

func assembleCommPage(r *web.Request, user *models.User, client *models.DomicilioClient, comm *models.DomicilioCommunication, lc *models.LegalCase) (pages.DomicilioCommunication, error) {
	canWork := auth.Authorize(r, policies.WorkDomicilioCommunication(comm)) == nil
	canManage := tenancy.Can(r, models.PermissionDomicilioManage)
	blockers, err := openBlockers(r, user, client, comm)
	if err != nil {
		return pages.DomicilioCommunication{}, err
	}
	cases, pubs, err := loadCommOptions(r, user.ID, client.FirmID, lc, canWork)
	if err != nil {
		return pages.DomicilioCommunication{}, err
	}

	return populateCommProps(r, user.ID, client, comm, blockers, cases, pubs, canWork, canManage)
}

func populateCommProps(r *web.Request, userID int64, client *models.DomicilioClient, comm *models.DomicilioCommunication, blockers []string, cases []pages.DomicilioCaseOption, pubs []pages.DomicilioPublicationOption, canWork, canManage bool) (pages.DomicilioCommunication, error) {
	rowPtr, err := findCommRow(r, userID, client.FirmID, client.ID, comm.ID, canManage)
	if err != nil {
		return pages.DomicilioCommunication{}, err
	}
	dl, err := findDeadline(r, client.FirmID, comm.DeadlineID)

	return pages.DomicilioCommunication{
		Firm: *tenancy.CurrentFirm(r), Communication: rowPtr, Content: comm.OpenedContent(), Deadline: dl,
		Client:  pages.DomicilioClientBrief{ID: client.ID, LegalName: client.LegalName, CNPJ: client.FormattedCNPJ(), LegalNature: client.LegalNature},
		Details: toCommDetails(comm), ConfirmationText: models.DomicilioConfirmationText(client, comm),
		OpenBlockers: blockers, Cases: cases, Publications: pubs, CanWork: canWork,
	}, err
}

func toCommDetails(comm *models.DomicilioCommunication) pages.DomicilioCommunicationDetails {
	return pages.DomicilioCommunicationDetails{
		IntimationKind: comm.IntimationKind, Personal: comm.Personal, SealedAtSource: comm.SealedAtSource,
		TermLength: comm.TermLength, TermUnit: comm.TermUnit, PortalCienciaOn: comm.PortalCienciaOn,
		DJENPublicationID: comm.DJENPublicationID,
	}
}

func findCommRow(ctx context.Context, userID, firmID, clientID, commID int64, canManage bool) (*pages.DomicilioCommunicationRow, error) {
	rows, err := communicationRows(ctx, userID, firmID, &clientID, canManage)
	if err != nil {
		return nil, err
	}
	for i := range rows {
		if rows[i].ID == commID {
			return &rows[i], nil
		}
	}

	return nil, nil
}

func loadCommOptions(ctx context.Context, userID, firmID int64, lc *models.LegalCase, canWork bool) ([]pages.DomicilioCaseOption, []pages.DomicilioPublicationOption, error) {
	cases := []pages.DomicilioCaseOption{}
	pubs := []pages.DomicilioPublicationOption{}
	if !canWork {
		return cases, pubs, nil
	}
	var err error
	cases, err = visibleCaseOptions(ctx, userID, firmID)
	if err != nil || lc == nil {
		return cases, pubs, err
	}
	pubs, err = casePublicationOptions(ctx, firmID, lc.ID)

	return cases, pubs, err
}

func visibleCaseOptions(ctx context.Context, userID, firmID int64) ([]pages.DomicilioCaseOption, error) {
	viewer, err := legalcase.ViewerFor(ctx, userID, firmID)
	if err != nil || viewer.FirmID == 0 {
		return []pages.DomicilioCaseOption{}, err
	}
	sqlIDs, args := viewer.VisibleCaseIDs(ctx)
	rows, err := model.Query[models.LegalCase]().WhereEq("firm_id", firmID).WhereRaw("id IN ("+sqlIDs+")", args...).Get(ctx)
	if err != nil {
		return nil, err
	}

	return sortedCaseOptions(rows), nil
}

func sortedCaseOptions(rows []models.LegalCase) []pages.DomicilioCaseOption {
	out := make([]pages.DomicilioCaseOption, 0, len(rows))
	for i := range rows {
		out = append(out, pages.DomicilioCaseOption{ID: rows[i].ID, Title: legalcase.TextOf(&rows[i]).Title})
	}
	sort.Slice(out, func(i, j int) bool {
		li, lj := strings.ToLower(out[i].Title), strings.ToLower(out[j].Title)
		if li == lj {
			return out[i].ID < out[j].ID
		}
		return li < lj
	})

	return out
}

func casePublicationOptions(ctx context.Context, firmID, caseID int64) ([]pages.DomicilioPublicationOption, error) {
	rows, err := model.Query[models.Publication]().WhereEq("firm_id", firmID).WhereEq("legal_case_id", caseID).
		WhereRaw("source <> 'stf_manual'").OrderByDesc("availability_date").OrderByDesc("id").Limit(50).Get(ctx)
	if err != nil {
		return nil, err
	}
	out := make([]pages.DomicilioPublicationOption, 0, len(rows))
	for i := range rows {
		out = append(out, pages.DomicilioPublicationOption{ID: rows[i].ID, AvailabilityDate: rows[i].AvailabilityDate, Tribunal: rows[i].Tribunal})
	}

	return out, nil
}

// UpdateCommunication links a communication to a case and optional DJEN publication.
func UpdateCommunication(r *web.Request) *web.Response {
	comm, err := visibleCommFromPath(r)
	if err == nil {
		err = auth.Authorize(r, policies.WorkDomicilioCommunication(comm))
	}
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[LinkCommunicationForm]()
	if err != nil {
		return web.Fail(err)
	}
	msg, err := linkCommunication(r, comm, in)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(communicationPath(comm.ID)).With("status", msg)
}

func linkCommunication(r *web.Request, comm *models.DomicilioCommunication, in LinkCommunicationForm) (string, error) {
	userID, firmID := models.CurrentUser(r).ID, tenancy.FirmID(r)
	if err := validateLinkInputs(r, userID, firmID, comm, in); err != nil {
		return "", err
	}
	if err := model.Update(r, comm, db.Values{"legal_case_id": *in.LegalCaseID, "djen_publication_id": in.DJENPublicationID}); err != nil {
		return "", err
	}
	if err := logCommLink(r, firmID, userID, comm, in); err != nil {
		return "", err
	}

	return applyOutcomeAfterLink(r, firmID, userID, comm)
}

func validateLinkInputs(ctx context.Context, userID, firmID int64, comm *models.DomicilioCommunication, in LinkCommunicationForm) error {
	visible, err := legalcase.CanViewID(ctx, userID, firmID, in.LegalCaseID)
	if err != nil || !visible {
		return visibleOrCaseErr(err)
	}
	if comm.DeadlineID != nil && (comm.LegalCaseID == nil || *comm.LegalCaseID != *in.LegalCaseID) {
		return refuse("legal_case_id", "A comunicação já gerou um prazo; o processo não pode mais ser trocado.")
	}
	if in.DJENPublicationID == nil {
		return nil
	}
	ok, err := model.Query[models.Publication]().WhereEq("id", *in.DJENPublicationID).WhereEq("firm_id", firmID).
		WhereEq("legal_case_id", *in.LegalCaseID).Exists(ctx)
	if err == nil && !ok {
		return refuse("djen_publication_id", "Selecione uma publicação deste processo.")
	}

	return err
}

func visibleOrCaseErr(err error) error {
	if err != nil {
		return err
	}

	return refuse("legal_case_id", "Selecione um processo do escritório.")
}

func logCommLink(ctx context.Context, firmID, userID int64, comm *models.DomicilioCommunication, in LinkCommunicationForm) error {
	id := comm.ID
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: "domicilio.linked",
		SubjectType: models.DomicilioSubjectCommunication, SubjectID: &id,
		Metadata: map[string]any{"legal_case_id": *in.LegalCaseID, "djen_publication_id": in.DJENPublicationID},
	})

	return err
}

func applyOutcomeAfterLink(ctx context.Context, firmID, userID int64, comm *models.DomicilioCommunication) (string, error) {
	if comm.Outcome != models.DomicilioOutcomePending {
		return "Comunicação vinculada ao processo.", nil
	}
	client, err := models.FindDomicilioClientForFirm(ctx, firmID, comm.DomicilioClientID)
	if err != nil {
		return "", err
	}
	applied, err := svc.Apply(ctx, client, comm, &userID)
	if err != nil {
		return "", err
	}
	if applied.Kind == svc.AppliedDeadlineCreated || applied.Kind == svc.AppliedDeadlineUpdated {
		return "Comunicação vinculada; o prazo foi criado.", nil
	}

	return "Comunicação vinculada ao processo.", nil
}

// StoreOpening executes "Abrir teor" after explicit confirmation.
func StoreOpening(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewDomicilios()); err != nil {
		return web.Fail(err)
	}
	comm, err := visibleCommFromPath(r)
	if err == nil {
		err = auth.Authorize(r, policies.OpenDomicilioCommunication(comm))
	}
	if err != nil {
		return web.Fail(err)
	}
	msg, err := performOpening(r, comm)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(communicationPath(comm.ID)).With("status", msg)
}

func performOpening(r *web.Request, comm *models.DomicilioCommunication) (string, error) {
	in, err := r.Validate[OpeningForm]()
	if err != nil {
		return "", err
	}
	if !in.Confirmed {
		return "", refuse("confirmed", "Confirme o registro de ciência para abrir a comunicação.")
	}
	user := models.CurrentUser(r)
	client, rep, err := validateOpenPreconditions(r, user, comm)
	if err != nil {
		return "", err
	}
	opened, reason, err := svc.Open(r, services.From(r).DomicilioAPI, client, comm, user, rep, models.DomicilioConfirmationText(client, comm))
	if err == nil && reason != "" {
		return "", refuse("confirmed", reason)
	}

	return openingStatusMessage(opened), err
}

func validateOpenPreconditions(r *web.Request, user *models.User, comm *models.DomicilioCommunication) (*models.DomicilioClient, *models.DomicilioRepresentative, error) {
	client, err := models.FindDomicilioClientForFirm(r, tenancy.FirmID(r), comm.DomicilioClientID)
	if err != nil {
		return nil, nil, err
	}
	blockers, err := openBlockers(r, user, client, comm)
	if err != nil {
		return nil, nil, err
	}
	if len(blockers) > 0 {
		return nil, nil, refuse("confirmed", blockers[0])
	}
	rep, err := models.RepresentativeForUser(r, client.ID, user.ID)
	if err == nil && rep == nil {
		return nil, nil, refuse("confirmed", "Você não está cadastrado como representante desta empresa.")
	}

	return client, rep, err
}

func openingStatusMessage(opened svc.Opened) string {
	created := opened.Applied.Kind == svc.AppliedDeadlineCreated || opened.Applied.Kind == svc.AppliedDeadlineUpdated
	if opened.Before {
		if created {
			return "A ciência já tinha sido registrada no Domicílio; o prazo foi criado a partir dela."
		}

		return "A ciência já tinha sido registrada no Domicílio."
	}
	if created {
		return "Ciência registrada e prazo criado."
	}
	if opened.Applied.Kind == svc.AppliedDeadlineFailed {
		return "Ciência registrada, mas o prazo não pôde ser calculado: crie-o manualmente agora."
	}

	return "Ciência registrada."
}

// StoreJustificationTask creates the suggested internal task for an unconfirmed private citation (J4).
func StoreJustificationTask(r *web.Request) *web.Response {
	comm, err := visibleCommFromPath(r)
	if err == nil {
		err = auth.Authorize(r, policies.WorkDomicilioCommunication(comm))
	}
	if err == nil {
		err = createJustificationTask(r, comm)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(communicationPath(comm.ID)).With("status", "Tarefa criada.")
}

func createJustificationTask(r *web.Request, comm *models.DomicilioCommunication) error {
	userID, firmID := models.CurrentUser(r).ID, tenancy.FirmID(r)
	if comm.Outcome != models.DomicilioOutcomeCitationNotConfirmed {
		return refuse("task", "Esta comunicação não tem alerta de citação não confirmada.")
	}
	if comm.TaskID != nil {
		return refuse("task", "A tarefa já foi criada.")
	}
	assignee, err := resolveTaskAssignee(r, firmID, userID, comm.LegalCaseID)
	if err != nil {
		return err
	}

	return persistTaskInTx(r, firmID, userID, assignee, comm)
}

func resolveTaskAssignee(ctx context.Context, firmID, userID int64, caseID *int64) (int64, error) {
	if caseID == nil {
		return userID, nil
	}
	lc, err := model.Query[models.LegalCase]().WhereEq("id", *caseID).WhereEq("firm_id", firmID).First(ctx)
	if err != nil || lc.ResponsibleUserID == nil {
		return userID, err
	}

	return *lc.ResponsibleUserID, nil
}

func persistTaskInTx(ctx context.Context, firmID, userID, assignee int64, comm *models.DomicilioCommunication) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		locked, err := model.Query[models.DomicilioCommunication]().WhereEq("id", comm.ID).WhereEq("firm_id", firmID).
			LockForUpdate().First(ctx)
		if err != nil || locked.TaskID != nil {
			return taskErrOrDuplicate(err)
		}

		return createAndLinkTask(ctx, firmID, userID, assignee, &locked)
	})
}

func taskErrOrDuplicate(err error) error {
	if err != nil {
		return err
	}

	return refuse("task", "A tarefa já foi criada.")
}

func createAndLinkTask(ctx context.Context, firmID, userID, assignee int64, locked *models.DomicilioCommunication) error {
	task := buildJustificationTask(firmID, userID, assignee, locked)
	if err := model.Create(ctx, &task); err != nil {
		return err
	}
	if err := model.Update(ctx, locked, db.Values{"task_id": task.ID}); err != nil {
		return err
	}
	id := locked.ID
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: "domicilio.justification_task_created",
		SubjectType: models.DomicilioSubjectCommunication, SubjectID: &id, Metadata: map[string]any{"task_id": task.ID},
	})

	return err
}

func buildJustificationTask(firmID, userID, assignee int64, comm *models.DomicilioCommunication) models.Task {
	desc := "Citação eletrônica de pessoa jurídica de direito privado não confirmada em 3 dias úteis no Domicílio Judicial Eletrônico. Sem justa causa, multa de até 5% do valor da causa (art. 246, § 1º-C, CPC)."

	return models.Task{
		FirmID: firmID, LegalCaseID: comm.LegalCaseID, AssigneeID: &assignee, Area: "law",
		Title: svc.JustificationTaskTitle, Description: &desc, Status: "todo",
		DueOn: comm.SuggestedTaskDueOn, Priority: "high", CreatedByID: &userID,
	}
}
