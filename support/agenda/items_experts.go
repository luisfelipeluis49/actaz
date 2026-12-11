package agenda

import (
	"context"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/zone"

	"github.com/luisfelipeluis49/actaz/models"
)

// ExpertExaminationItem is a dated event of an open expert examination: the
// examination itself or the report due date the court set (shown as typed in).
type ExpertExaminationItem struct {
	Kind              ItemKind    `json:"kind"`
	ID                int64       `json:"id"`
	Title             string      `json:"title"`
	Area              models.Area `json:"area"`
	Date              date.Date   `json:"date"`
	ExaminationEvent  string      `json:"examination_event"`
	Time              *string     `json:"time"`
	Place             *string     `json:"place"`
	Status            string      `json:"status"`
	LegalCaseID       int64       `json:"legal_case_id"`
	CaseTitle         *string     `json:"case_title"`
	ResponsibleUserID *int64      `json:"responsible_user_id"`
	ResponsibleName   *string     `json:"responsible_name"`
}

func (i ExpertExaminationItem) sortKey() (date.Date, int, string) {
	if i.Time != nil {
		return i.Date, 3, *i.Time
	}

	return i.Date, 0, ""
}

type examinationRow struct {
	ID                int64      `db:"id"`
	LegalCaseID       int64      `db:"legal_case_id"`
	ResponsibleUserID *int64     `db:"responsible_user_id"`
	ExpertName        string     `db:"expert_name"`
	ExaminationAt     *time.Time `db:"examination_at"`
	ExaminationPlace  *string    `db:"examination_place"`
	ReportDueOn       *date.Date `db:"report_due_on"`
	Status            string     `db:"status"`
}

func collectExpertDates(ctx context.Context, s Scope, start, end date.Date) ([]Item, error) {
	if !allowsCaseEvents(s) {
		return []Item{}, nil
	}
	from, to := DayStart(start), DayStart(end.AddDays(1))
	c := caseEvents(ctx, s, "responsible_user_id")
	c.add("status <> 'concluded'")
	c.add("(examination_at >= ? AND examination_at < ?) OR (report_due_on >= ? AND report_due_on <= ?)", from, to, start, end)
	rows, err := db.Select[examinationRow](ctx, "SELECT id, legal_case_id, responsible_user_id, expert_name, examination_at, examination_place, report_due_on, status FROM expert_examinations WHERE "+c.where()+" ORDER BY id", c.args...)

	return examinationItems(s, rows, start, end), err
}

func examinationItems(s Scope, rows []examinationRow, start, end date.Date) []Item {
	items := []Item{}
	for _, e := range rows {
		if _, visible := s.CaseTitles[e.LegalCaseID]; !visible {
			continue
		}
		if e.ExaminationAt != nil {
			local := e.ExaminationAt.In(zone.Location)
			if day := date.Of(local); !day.Before(start) && !day.After(end) {
				clock := local.Format("15:04")
				items = append(items, examinationItem(s, e, day, "examination", &clock))
			}
		}
		if due := e.ReportDueOn; due != nil && e.Status != "report_filed" && !due.Before(start) && !due.After(end) {
			items = append(items, examinationItem(s, e, *due, "report_due", nil))
		}
	}

	return items
}

func examinationItem(s Scope, e examinationRow, day date.Date, event string, clock *string) ExpertExaminationItem {
	return ExpertExaminationItem{
		Kind: KindExpertExamination, ID: e.ID, Title: "Perícia — " + e.ExpertName, Area: models.AreaLaw, Date: day,
		ExaminationEvent: event, Time: clock, Place: e.ExaminationPlace, Status: e.Status,
		LegalCaseID: e.LegalCaseID, CaseTitle: s.CaseTitle(&e.LegalCaseID),
		ResponsibleUserID: e.ResponsibleUserID, ResponsibleName: s.MemberName(e.ResponsibleUserID),
	}
}
