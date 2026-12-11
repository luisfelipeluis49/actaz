package agenda

import (
	"time"

	"go.laravel.com/date"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// action names an audit entry; subject names the kind of record it is about.
type (
	action  string
	subject string
)

// The audit actions of the agenda, as the Rust app wrote them.
const (
	taskCreated        action = "task.created"
	taskUpdated        action = "task.updated"
	taskDeleted        action = "task.deleted"
	taskStatusChanged  action = "task.status_changed"
	appointmentCreated action = "appointment.created"
	appointmentUpdated action = "appointment.updated"
	appointmentDeleted action = "appointment.deleted"
)

// The audited record kinds (activity_log.subject_type).
const (
	subjectTask        subject = "Task"
	subjectAppointment subject = "Appointment"
)

// Metadata of each audit entry. They hold IDs and enumerated values only,
// never free text of a sealed case (AGENTS.md rule 3). Keys match Rust.
type (
	taskMeta struct {
		Area        models.Area         `json:"area"`
		Status      models.TaskStatus   `json:"status"`
		Priority    models.TaskPriority `json:"priority"`
		AssigneeID  *int64              `json:"assignee_id"`
		LegalCaseID *int64              `json:"legal_case_id"`
		DueOn       *date.Date          `json:"due_on"`
	}
	taskChangedMeta struct {
		Fields []string `json:"fields"`
	}
	taskDeletedMeta struct {
		Title  string            `json:"title"`
		Status models.TaskStatus `json:"status"`
	}
	statusChangeMeta struct {
		From models.TaskStatus `json:"from"`
		To   models.TaskStatus `json:"to"`
	}
	appointmentMeta struct {
		Area              models.Area `json:"area"`
		StartsAt          time.Time   `json:"starts_at"`
		EndsAt            time.Time   `json:"ends_at"`
		ResponsibleUserID *int64      `json:"responsible_user_id"`
		LegalCaseID       *int64      `json:"legal_case_id"`
	}
	appointmentDeletedMeta struct {
		Title    string    `json:"title"`
		StartsAt time.Time `json:"starts_at"`
	}
)

// record appends an audit entry for the acting member.
func record(r *web.Request, act action, kind subject, id int64, metadata any) error {
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	_, err := models.RecordActivity(r, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: string(act), SubjectType: string(kind), SubjectID: &id, Metadata: metadata,
	})

	return err
}
