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

	return record(r, "task.created", "Task", task.ID, taskMetadata(task))
}

func refuseTaskLinks(r *web.Request, form TaskForm) *web.Response {
	return firstRefusal(
		func() *web.Response { return ensureMember(r, form.AssigneeID, "assignee_id") },
		func() *web.Response { return ensureLinkableCase(r, form.LegalCaseID) },
	)
}

func taskMetadata(t models.Task) map[string]any {
	return map[string]any{
		"area": t.Area, "status": t.Status, "priority": t.Priority, "assignee_id": t.AssigneeID,
		"legal_case_id": t.LegalCaseID, "due_on": t.DueOn,
	}
}

// findTask loads the task named by the route inside the firm and authorizes
// changing it. Another firm's task, or one linked to a case the member may not
// see, answers 404 like a missing ID.
func findTask(r *web.Request) (models.Task, error) {
	if err := auth.Authorize(r, policies.ManageAgenda()); err != nil {
		return models.Task{}, err
	}
	task, err := model.Query[models.Task]().Scope(tenancy.InCurrentFirm[models.Task](r)).FromRoute(r, "id")
	if err != nil {
		return task, err
	}

	return task, auth.Authorize(r, policies.ManageTask(&task))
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

	return record(r, "task.updated", "Task", task.ID, map[string]any{"fields": changed})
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
	meta := map[string]any{"title": task.Title, "status": task.Status}
	if err := record(r, "task.deleted", "Task", task.ID, meta); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Tarefa excluída.")
}
