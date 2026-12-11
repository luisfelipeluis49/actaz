package agenda

import (
	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// StoreTask creates a task in the member's firm; it starts in the todo column.
func StoreTask(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageAgenda()); err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[TaskForm]()
	if err != nil {
		return web.Fail(err)
	}
	if refusal := refuseTaskLinks(r, form); refusal != nil {
		return refusal
	}
	if err := createTask(r, form); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Tarefa criada.")
}

func createTask(r *web.Request, form TaskForm) error {
	userID := models.CurrentUser(r).ID
	task := models.Task{
		FirmID: tenancy.FirmID(r), LegalCaseID: form.LegalCaseID, AssigneeID: form.AssigneeID, Area: form.Area,
		Title: form.Title, Description: form.Description, Status: models.TaskTodo, DueOn: form.DueOn,
		Priority: form.Priority, CreatedByID: &userID,
	}
	if err := model.Create(r, &task); err != nil {
		return err
	}

	return record(r, taskCreated, subjectTask, task.ID, taskMetadata(task))
}

func refuseTaskLinks(r *web.Request, form TaskForm) *web.Response {
	return firstRefusal(
		func() *web.Response { return ensureMember(r, form.AssigneeID, "assignee_id") },
		func() *web.Response { return ensureLinkableCase(r, form.LegalCaseID) },
	)
}

func taskMetadata(t models.Task) taskMeta {
	return taskMeta{
		Area: t.Area, Status: t.Status, Priority: t.Priority, AssigneeID: t.AssigneeID,
		LegalCaseID: t.LegalCaseID, DueOn: t.DueOn,
	}
}

// findTask loads the task named by the route inside the firm and authorizes
// changing it (see findOwned).
func findTask(r *web.Request) (models.Task, error) {
	return findOwned(r, policies.OwnTask)
}

// UpdateTask edits a task. Editing never moves the card.
func UpdateTask(r *web.Request) *web.Response {
	task, err := findTask(r)
	if err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[TaskForm]()
	if err != nil {
		return web.Fail(err)
	}
	if refusal := refuseTaskLinks(r, form); refusal != nil {
		return refusal
	}
	if err := editTask(r, task, form); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Tarefa atualizada.")
}

func editTask(r *web.Request, task models.Task, form TaskForm) error {
	changed := changedFields(task, form)
	if err := model.Update(r, &task, taskValues(form)); err != nil {
		return err
	}

	return record(r, taskUpdated, subjectTask, task.ID, taskChangedMeta{Fields: changed})
}

func taskValues(form TaskForm) db.Values {
	return db.Values{
		"title": form.Title, "description": form.Description, "area": form.Area, "priority": form.Priority,
		"assignee_id": form.AssigneeID, "due_on": form.DueOn, "legal_case_id": form.LegalCaseID,
	}
}

// DestroyTask deletes a task and logs its title and column.
func DestroyTask(r *web.Request) *web.Response {
	task, err := findTask(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := model.Delete(r, &task); err != nil {
		return web.Fail(err)
	}
	if err := record(r, taskDeleted, subjectTask, task.ID, taskDeletedMeta{Title: task.Title, Status: task.Status}); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Tarefa excluída.")
}
