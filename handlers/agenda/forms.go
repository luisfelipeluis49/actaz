package agenda

import (
	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
)

const (
	maxChars       = "Use no máximo :max caracteres."
	invalidArea    = "Selecione uma área válida."
	localDateTime  = "2006-01-02T15:04"
	invalidMoment  = "Informe data e hora válidas."
	invalidDueDate = "Informe uma data válida."
)

// TaskForm is the task dialog. It is never bound into a model.
type TaskForm struct {
	Title       string              `json:"title"`
	Description *string             `json:"description"`
	Area        models.Area         `json:"area"`
	Priority    models.TaskPriority `json:"priority"`
	AssigneeID  *int64              `json:"assignee_id"`
	DueOn       *date.Date          `json:"due_on"`
	LegalCaseID *int64              `json:"legal_case_id"`
}

// Authorize sends guests to the login page before the form is validated.
func (TaskForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *TaskForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Title, rule.Required.Message("Informe o título da tarefa."), rule.Max(255).Message(maxChars)),
		rule.Field(&f.Description, rule.Max(5000).Message(maxChars)),
		rule.Field(&f.Area, rule.Required.Message(invalidArea), rule.In(models.AreaCRM, models.AreaLaw, models.AreaADM).Message(invalidArea)),
		rule.Field(&f.Priority,
			rule.Required.Message("Selecione uma prioridade válida."),
			rule.In(models.TaskPriorityLow, models.TaskPriorityNormal, models.TaskPriorityHigh).Message("Selecione uma prioridade válida.")),
		rule.Field(&f.DueOn).Invalid(invalidDueDate),
	)
}

// TaskStatusForm moves a card between Kanban columns.
type TaskStatusForm struct {
	Status models.TaskStatus `json:"status"`
}

// Authorize sends guests to the login page before the form is validated.
func (TaskStatusForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires one of the three columns.
func (f *TaskStatusForm) Rules() validation.Rules {
	const invalid = "Selecione uma coluna válida."

	return validation.For(f,
		rule.Field(&f.Status, rule.Required.Message(invalid), rule.In(models.TaskTodo, models.TaskInProgress, models.TaskDone).Message(invalid)))
}

// AppointmentForm is the appointment dialog; times are São Paulo wall-clock
// values as a `datetime-local` input sends them.
type AppointmentForm struct {
	Title             string      `json:"title"`
	Area              models.Area `json:"area"`
	StartsAt          string      `json:"starts_at"`
	EndsAt            string      `json:"ends_at"`
	AllDay            bool        `json:"all_day"`
	Location          *string     `json:"location"`
	ResponsibleUserID *int64      `json:"responsible_user_id"`
	LegalCaseID       *int64      `json:"legal_case_id"`
	Notes             *string     `json:"notes"`
}

// Authorize sends guests to the login page before the form is validated.
func (AppointmentForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *AppointmentForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Title, rule.Required.Message("Informe o título do compromisso."), rule.Max(255).Message(maxChars)),
		rule.Field(&f.Area, rule.Required.Message(invalidArea), rule.In(models.AreaCRM, models.AreaLaw, models.AreaADM).Message(invalidArea)),
		rule.Field(&f.StartsAt, rule.Required.Message("Informe o início."), rule.DateFormat(localDateTime).Message(invalidMoment)),
		rule.Field(&f.EndsAt, rule.Required.Message("Informe o término."), rule.DateFormat(localDateTime).Message(invalidMoment)),
		rule.Field(&f.Location, rule.Max(500).Message(maxChars)),
		rule.Field(&f.Notes, rule.Max(5000).Message(maxChars)),
	)
}
