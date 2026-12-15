package cases

import (
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/handlers/courtevents"
	"github.com/luisfelipeluis49/actaz/handlers/docreqs"
	"github.com/luisfelipeluis49/actaz/handlers/processmonitoring"
	"github.com/luisfelipeluis49/actaz/handlers/stagnation"
	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/docvalidation"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission keys of the dossier's side panels, owned by other modules.
const (
	permissionExpenses  = "expense.log"
	permissionFees      = "finance.view"
	permissionDocuments = "documentos.validar"
	permissionPortal    = "portal.gerir"
	activityLimit       = 100
)

// Show renders the case dossier. The page is never cached and its history is
// encrypted: it holds a case's text. Opening a sealed case is logged, and so is
// opening a confidential one.
func Show(r *web.Request) *web.Response {
	row, err := routeCase(r)
	if err == nil {
		err = auth.Authorize(r, policies.ViewCase(row))
	}
	if err == nil {
		err = logDossier(r, row)
	}
	var page pages.Dossier
	if err == nil {
		page, err = dossierOf(r, row)
	}
	if err != nil {
		return web.Fail(err)
	}

	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func logDossier(r *web.Request, row *models.LegalCase) error {
	actor := models.CurrentUser(r).ID
	if err := legalcase.RecordView(r, row, actor, legalcase.SurfaceDossier); err != nil {
		return err
	}

	return legalcase.RecordOpen(r, row, actor, nil)
}

func dossierOf(r *web.Request, row *models.LegalCase) (pages.Dossier, error) {
	panel, err := confidentiality(r, row)
	if err != nil {
		return pages.Dossier{}, err
	}
	firm := *tenancy.CurrentFirm(r)
	page := pages.Dossier{
		Firm: firm, Confidentiality: panel, CanManage: allowed(r, policies.UpdateCase(row)),
		CanLogExpenses: tenancy.Can(r, permissionExpenses), CanViewFees: tenancy.Can(r, permissionFees),
		CanValidateDocuments: tenancy.Can(r, permissionDocuments), CanManagePortal: tenancy.Can(r, permissionPortal),
		AIValidationEnabled: docvalidation.EffectiveErpAIEnabled(services.From(r).Settings.Gemini.IsConfigured(), &firm),
		PracticeAreas:       areaOptions(), LegalCase: viewOf(row), PortalEnabled: row.PortalEnabled,
		PortalStatusSummary: portalSummary(row), PortalPublications: []any{}, DocumentKinds: docreqs.ExpectedKindOptions(),
		DocumentRequirements: []pages.DocumentRequirementView{}, CaseContacts: []pages.CaseContactOption{},
		CaseVaultDocuments: []pages.CaseVaultOption{}, Deadlines: []pages.DeadlineRow{},
	}

	return related(r, row, page)
}

func portalSummary(row *models.LegalCase) *string {
	if row.PortalStatusSummary == nil {
		return nil
	}

	return &row.PortalStatusSummary.Value
}

// related adds the client, the responsible lawyer, the tasks and the timeline.
func related(r *web.Request, row *models.LegalCase, page pages.Dossier) (pages.Dossier, error) {
	var err error
	if page.Client, err = clientOf(r, row.ContactID); err != nil {
		return page, err
	}
	if page.Responsible, err = responsibleOf(r, row.ResponsibleUserID); err != nil {
		return page, err
	}
	if page.Tasks, err = tasksOf(r, row); err != nil {
		return page, err
	}
	if page.Activity, err = timeline(r, row); err != nil {
		return page, err
	}

	return withSections(r, row, page)
}

// withSections adds the sections other modules own: stall periods, hearings and
// expert examinations, document requirements, and deadlines.
func withSections(r *web.Request, row *models.LegalCase, page pages.Dossier) (pages.Dossier, error) {
	var err error
	if page.StallPeriods, err = stagnation.DossierSection(r, row); err != nil {
		return page, err
	}
	if page.CourtEvents, err = courtevents.DossierSection(r, row); err != nil {
		return page, err
	}
	if page.DocumentRequirements, page.CaseContacts, page.CaseVaultDocuments, err = docreqs.DossierSection(r, row); err != nil {
		return page, err
	}
	if page.ProcessMonitoring, err = processmonitoring.DossierSection(r, row); err != nil {
		return page, err
	}
	page.Deadlines, err = deadlineRows(r, row)

	return page, err
}

func clientOf(r *web.Request, id *int64) (*pages.Client, error) {
	if id == nil {
		return nil, nil
	}
	c, err := model.Query[models.Contact]().Scope(tenancy.InCurrentFirm[models.Contact](r)).WhereEq("id", *id).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &pages.Client{ID: c.ID, Name: c.Name, Email: c.Email, Phone: c.Phone}, err
}

func responsibleOf(r *web.Request, id *int64) (*pages.Person, error) {
	if id == nil {
		return nil, nil
	}
	names, err := userNames(r, []int64{*id})
	name, ok := names[*id]
	if !ok {
		return nil, err
	}

	return &pages.Person{ID: *id, Name: name}, err
}

func tasksOf(r *web.Request, row *models.LegalCase) ([]pages.TaskRow, error) {
	tasks, err := model.Query[models.Task]().WhereEq("firm_id", row.FirmID).WhereEq("legal_case_id", row.ID).
		OrderBy("due_on").OrderBy("id").Get(r)
	names, nerr := userNames(r, idsFrom(tasks))
	rows := make([]pages.TaskRow, 0, len(tasks))
	for _, t := range tasks {
		rows = append(rows, pages.TaskRow{
			ID: t.ID, Title: t.Title, Status: string(t.Status), Area: string(t.Area), DueOn: t.DueOn, AssigneeName: nameOf(names, t.AssigneeID),
		})
	}
	if err == nil {
		err = nerr
	}

	return rows, err
}

func idsFrom(tasks []models.Task) []int64 {
	ids := make([]int64, 0, len(tasks))
	for _, t := range tasks {
		if t.AssigneeID != nil {
			ids = append(ids, *t.AssigneeID)
		}
	}

	return ids
}

// timeline is the case's latest activity: names and ids, never text.
func timeline(r *web.Request, row *models.LegalCase) ([]pages.ActivityRow, error) {
	logs, err := db.Select[models.ActivityLog](r, `SELECT * FROM activity_log
		WHERE firm_id = ? AND subject_type = ? AND subject_id = ? ORDER BY created_at DESC, id DESC LIMIT ?`,
		row.FirmID, subjectCase, row.ID, activityLimit)
	names, nerr := userNames(r, actorIDs(logs))
	out := make([]pages.ActivityRow, 0, len(logs))
	for _, l := range logs {
		out = append(out, pages.ActivityRow{ID: l.ID, Action: l.Action, UserName: nameOf(names, l.UserID), Metadata: l.Metadata.V, CreatedAt: l.CreatedAt})
	}
	if err == nil {
		err = nerr
	}

	return out, err
}

func actorIDs(logs []models.ActivityLog) []int64 {
	ids := make([]int64, 0, len(logs))
	for _, l := range logs {
		if l.UserID != nil {
			ids = append(ids, *l.UserID)
		}
	}

	return ids
}
