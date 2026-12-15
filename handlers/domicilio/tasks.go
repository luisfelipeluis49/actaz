package domicilio

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// StoreJustificationTask creates the suggested internal task for an unconfirmed private citation (J4).
func StoreJustificationTask(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewDomicilios()); err != nil {
		return web.Fail(err)
	}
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
		if err != nil {
			return err
		}
		if locked.Outcome != models.DomicilioOutcomeCitationNotConfirmed {
			return refuse("task", "Esta comunicação não tem alerta de citação não confirmada.")
		}
		if locked.TaskID != nil {
			return refuse("task", "A tarefa já foi criada.")
		}

		return createAndLinkTask(ctx, firmID, userID, assignee, &locked)
	})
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
