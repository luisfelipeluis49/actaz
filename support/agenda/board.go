package agenda

import (
	"context"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// MaxBoardTasks caps the cards one board request returns.
const MaxBoardTasks = 500

// TaskCard is a task as the Kanban board shows it.
type TaskCard struct {
	ID           int64               `json:"id"`
	Title        string              `json:"title"`
	Description  *string             `json:"description"`
	Area         models.Area         `json:"area"`
	Status       models.TaskStatus   `json:"status"`
	Priority     models.TaskPriority `json:"priority"`
	DueOn        *date.Date          `json:"due_on"`
	AssigneeID   *int64              `json:"assignee_id"`
	AssigneeName *string             `json:"assignee_name"`
	LegalCaseID  *int64              `json:"legal_case_id"`
	CaseTitle    *string             `json:"case_title"`
	CompletedAt  *time.Time          `json:"completed_at"`
}

// BoardTasks lists the firm's tasks the scope allows, by due date then ID.
func BoardTasks(ctx context.Context, s Scope, from, to *date.Date) ([]TaskCard, error) {
	q := dueRange(scopedQuery[models.Task](ctx, s, "assignee_id"), from, to)
	tasks, err := q.OrderBy("due_on").OrderBy("id").Limit(MaxBoardTasks).Get(ctx)

	return cards(s, tasks), err
}

// scopedQuery starts a query on a task or appointment table with what every
// agenda read shares: the viewer's firm, the area, the assignee column (which
// differs by table), the case filter and the optional-case visibility rule.
func scopedQuery[T any](ctx context.Context, s Scope, assigneeColumn string) *model.Builder[T] {
	q := model.Query[T]().WhereEq("firm_id", s.Viewer.FirmID)
	if s.Area != "" {
		q = q.WhereEq("area", s.Area)
	}
	if s.AssigneeID != nil {
		q = q.WhereEq(assigneeColumn, *s.AssigneeID)
	}
	if s.LegalCaseID != nil {
		q = q.WhereEq("legal_case_id", *s.LegalCaseID)
	}
	sql, args := s.OptionalCaseClause(ctx, "legal_case_id")

	return q.WhereRaw(sql, args...)
}

func dueRange(q *model.Builder[models.Task], from, to *date.Date) *model.Builder[models.Task] {
	if from != nil {
		q = q.WhereGe("due_on", *from)
	}
	if to != nil {
		q = q.WhereLe("due_on", *to)
	}

	return q
}

func cards(s Scope, tasks []models.Task) []TaskCard {
	out := make([]TaskCard, 0, len(tasks))
	for _, t := range tasks {
		out = append(out, TaskCard{
			ID: t.ID, Title: t.Title, Description: t.Description, Area: t.Area, Status: t.Status,
			Priority: t.Priority, DueOn: t.DueOn, AssigneeID: t.AssigneeID, AssigneeName: s.MemberName(t.AssigneeID),
			LegalCaseID: t.LegalCaseID, CaseTitle: s.CaseTitle(t.LegalCaseID), CompletedAt: t.CompletedAt,
		})
	}

	return out
}
