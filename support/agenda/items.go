package agenda

import (
	"context"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"

	"github.com/luisfelipeluis49/actaz/support/zone"
)

// ItemKind tags the union the page switches on (Rust `kind`, snake_case).
type ItemKind string

// The kinds of agenda item.
const (
	KindAppointment       ItemKind = "appointment"
	KindTask              ItemKind = "task"
	KindDeadline          ItemKind = "deadline"
	KindHearing           ItemKind = "hearing"
	KindExpertExamination ItemKind = "expert_examination"
)

// Item is one dated entry of the merged agenda. Each kind is a struct with a
// `kind` field, so the page receives a tagged union (Rust AgendaItem).
type Item interface {
	// sortKey orders the merged list: date, then rank (deadlines and untimed
	// events 0, tasks 1, all-day appointments 2, timed events 3), then time.
	sortKey() (date.Date, int, string)
}

// AppointmentItem is an appointment shown on its local days.
type AppointmentItem struct {
	Kind              ItemKind    `json:"kind"`
	ID                int64       `json:"id"`
	Title             string      `json:"title"`
	Area              models.Area `json:"area"`
	Date              date.Date   `json:"date"`
	EndDate           date.Date   `json:"end_date"`
	StartTime         string      `json:"start_time"`
	EndTime           string      `json:"end_time"`
	StartsLocal       string      `json:"starts_local"`
	EndsLocal         string      `json:"ends_local"`
	StartsAt          time.Time   `json:"starts_at"`
	EndsAt            time.Time   `json:"ends_at"`
	AllDay            bool        `json:"all_day"`
	Location          *string     `json:"location"`
	Notes             *string     `json:"notes"`
	LegalCaseID       *int64      `json:"legal_case_id"`
	CaseTitle         *string     `json:"case_title"`
	ResponsibleUserID *int64      `json:"responsible_user_id"`
	ResponsibleName   *string     `json:"responsible_name"`
}

func (i AppointmentItem) sortKey() (date.Date, int, string) {
	if i.AllDay {
		return i.Date, 2, ""
	}

	return i.Date, 3, i.StartTime
}

// TaskDueItem is the due date of a task.
type TaskDueItem struct {
	Kind              ItemKind            `json:"kind"`
	ID                int64               `json:"id"`
	Title             string              `json:"title"`
	Area              models.Area         `json:"area"`
	Date              date.Date           `json:"date"`
	Status            models.TaskStatus   `json:"status"`
	Priority          models.TaskPriority `json:"priority"`
	LegalCaseID       *int64              `json:"legal_case_id"`
	CaseTitle         *string             `json:"case_title"`
	ResponsibleUserID *int64              `json:"responsible_user_id"`
	ResponsibleName   *string             `json:"responsible_name"`
}

func (i TaskDueItem) sortKey() (date.Date, int, string) { return i.Date, 1, "" }

// Collect returns every item between start and end (inclusive local days) the
// scope allows, sorted by date.
func Collect(ctx context.Context, s Scope, start, end date.Date) ([]Item, error) {
	items := []Item{}
	for _, collect := range []func(context.Context, Scope, date.Date, date.Date) ([]Item, error){
		collectAppointments, collectTaskDueDates, collectDeadlineDates, collectHearings, collectExpertDates,
	} {
		found, err := collect(ctx, s, start, end)
		if err != nil {
			return nil, err
		}
		items = append(items, found...)
	}
	sortBy(items, func(a, b Item) bool { return lessKey(a, b) })

	return items, nil
}

func lessKey(a, b Item) bool {
	da, ra, ta := a.sortKey()
	db, rb, tb := b.sortKey()
	if da != db {
		return da.Before(db)
	}
	if ra != rb {
		return ra < rb
	}

	return ta < tb
}

func collectAppointments(ctx context.Context, s Scope, start, end date.Date) ([]Item, error) {
	rows, err := scopedQuery[models.Appointment](ctx, s, "responsible_user_id").
		WhereLt("starts_at", DayStart(end.AddDays(1))).WhereGe("ends_at", DayStart(start)).OrderBy("starts_at").Get(ctx)

	return appointmentItems(s, rows), err
}

func appointmentItems(s Scope, rows []models.Appointment) []Item {
	items := make([]Item, 0, len(rows))
	for _, a := range rows {
		starts, ends := a.StartsAt.In(zone.Location), a.EndsAt.In(zone.Location)
		items = append(items, AppointmentItem{
			Kind: KindAppointment, ID: a.ID, Title: a.Title, Area: a.Area, Date: date.Of(starts), EndDate: date.Of(ends),
			StartTime: starts.Format("15:04"), EndTime: ends.Format("15:04"),
			StartsLocal: starts.Format("2006-01-02T15:04"), EndsLocal: ends.Format("2006-01-02T15:04"),
			StartsAt: a.StartsAt.UTC(), EndsAt: a.EndsAt.UTC(), AllDay: a.AllDay, Location: a.Location, Notes: a.Notes,
			LegalCaseID: a.LegalCaseID, CaseTitle: s.CaseTitle(a.LegalCaseID),
			ResponsibleUserID: a.ResponsibleUserID, ResponsibleName: s.MemberName(a.ResponsibleUserID),
		})
	}

	return items
}

func collectTaskDueDates(ctx context.Context, s Scope, start, end date.Date) ([]Item, error) {
	rows, err := scopedQuery[models.Task](ctx, s, "assignee_id").
		WhereGe("due_on", start).WhereLe("due_on", end).OrderBy("id").Get(ctx)

	return taskItems(s, rows), err
}

func taskItems(s Scope, rows []models.Task) []Item {
	items := make([]Item, 0, len(rows))
	for _, t := range rows {
		if t.DueOn == nil {
			continue
		}
		items = append(items, TaskDueItem{
			Kind: KindTask, ID: t.ID, Title: t.Title, Area: t.Area, Date: *t.DueOn, Status: t.Status, Priority: t.Priority,
			LegalCaseID: t.LegalCaseID, CaseTitle: s.CaseTitle(t.LegalCaseID),
			ResponsibleUserID: t.AssigneeID, ResponsibleName: s.MemberName(t.AssigneeID),
		})
	}

	return items
}
