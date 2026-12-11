package agenda

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

// DeadlineItem is a read-only date of a deadline: its internal target (soft)
// or its fatal date. The deadline engine owns how the dates are computed.
type DeadlineItem struct {
	Kind                ItemKind    `json:"kind"`
	ID                  int64       `json:"id"`
	Title               string      `json:"title"`
	Area                models.Area `json:"area"`
	Date                date.Date   `json:"date"`
	DeadlineDate        string      `json:"deadline_date"`
	DeadlineKind        string      `json:"deadline_kind"`
	LegalCaseID         int64       `json:"legal_case_id"`
	CaseTitle           *string     `json:"case_title"`
	ResponsibleUserID   *int64      `json:"responsible_user_id"`
	ResponsibleName     *string     `json:"responsible_name"`
	PublicationReviewID *int64      `json:"publication_review_id"`
}

func (i DeadlineItem) sortKey() (date.Date, int, string) { return i.Date, 0, "" }

type deadlineRow struct {
	ID            int64     `db:"id"`
	Title         string    `db:"title"`
	Kind          string    `db:"kind"`
	LegalCaseID   int64     `db:"legal_case_id"`
	AssigneeID    *int64    `db:"assignee_id"`
	SoftDeadline  date.Date `db:"soft_deadline"`
	FatalDeadline date.Date `db:"fatal_deadline"`
}

type reviewRow struct {
	ID         int64 `db:"id"`
	DeadlineID int64 `db:"deadline_id"`
}

// collectDeadlineDates lists open deadlines (not completed, not cancelled)
// whose soft or fatal date falls in the range, one item per date in range.
func collectDeadlineDates(ctx context.Context, s Scope, start, end date.Date) ([]Item, error) {
	if !allowsCaseEvents(s) {
		return []Item{}, nil
	}
	c := caseEvents(ctx, s, "assignee_id")
	c.add("completed_at IS NULL AND cancelled_at IS NULL")
	c.add("(soft_deadline >= ? AND soft_deadline <= ?) OR (fatal_deadline >= ? AND fatal_deadline <= ?)", start, end, start, end)
	rows, err := db.Select[deadlineRow](ctx, "SELECT id, title, kind, legal_case_id, assignee_id, soft_deadline, fatal_deadline FROM deadlines WHERE "+c.where()+" ORDER BY id", c.args...)
	if err != nil {
		return nil, err
	}
	reviews, err := pendingReviews(ctx, s.Viewer.FirmID)

	return deadlineItems(s, rows, reviews, start, end), err
}

// pendingReviews maps a deadline to its pending publication review (#91).
func pendingReviews(ctx context.Context, firmID int64) (map[int64]int64, error) {
	rows, err := db.Select[reviewRow](ctx, "SELECT id, deadline_id FROM publication_reviews WHERE firm_id = ? AND status = 'pending' ORDER BY id", firmID)
	byDeadline := make(map[int64]int64, len(rows))
	for _, row := range rows {
		byDeadline[row.DeadlineID] = row.ID
	}

	return byDeadline, err
}

func deadlineItems(s Scope, rows []deadlineRow, reviews map[int64]int64, start, end date.Date) []Item {
	items := []Item{}
	for _, d := range rows {
		for _, which := range []struct {
			name string
			at   date.Date
		}{{"soft", d.SoftDeadline}, {"fatal", d.FatalDeadline}} {
			if which.at.Before(start) || which.at.After(end) {
				continue
			}
			items = append(items, newDeadlineItem(s, d, which.name, which.at, reviews))
		}
	}

	return items
}

func newDeadlineItem(s Scope, d deadlineRow, name string, at date.Date, reviews map[int64]int64) DeadlineItem {
	item := DeadlineItem{
		Kind: KindDeadline, ID: d.ID, Title: d.Title, Area: models.AreaLaw, Date: at, DeadlineDate: name, DeadlineKind: d.Kind,
		LegalCaseID: d.LegalCaseID, CaseTitle: s.CaseTitle(&d.LegalCaseID),
		ResponsibleUserID: d.AssigneeID, ResponsibleName: s.MemberName(d.AssigneeID),
	}
	if id, ok := reviews[d.ID]; ok {
		item.PublicationReviewID = &id
	}

	return item
}
