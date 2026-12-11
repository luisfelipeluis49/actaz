package agenda

import (
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
)

// MoveTask moves a card between Kanban columns. Reaching `done` stamps
// completed_at; any other column clears it. Dropping a card on its own column
// changes nothing and logs nothing.
func MoveTask(r *web.Request) *web.Response {
	task, err := findTask(r)
	if err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[TaskStatusForm]()
	if err != nil {
		return web.Fail(err)
	}
	if task.Status != form.Status {
		if err := moveTask(r, task, form.Status); err != nil {
			return web.Fail(err)
		}
	}

	return web.Back()
}

func moveTask(r *web.Request, task models.Task, status models.TaskStatus) error {
	from := task.Status
	if err := model.Update(r, &task, db.Values{"status": status, "completed_at": completedAt(r, status)}); err != nil {
		return err
	}

	return record(r, taskStatusChanged, subjectTask, task.ID, statusChangeMeta{From: from, To: task.Status})
}

func completedAt(r *web.Request, status models.TaskStatus) any {
	if status != models.TaskDone {
		return nil
	}

	return date.Now(r).UTC()
}
