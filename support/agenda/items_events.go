package agenda

import (
	"context"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/zone"

	"github.com/luisfelipeluis49/actaz/models"
)

// HearingItem is a hearing of a case; cancelled hearings are left out.
type HearingItem struct {
	Kind              ItemKind    `json:"kind"`
	ID                int64       `json:"id"`
	Title             string      `json:"title"`
	Area              models.Area `json:"area"`
	Date              date.Date   `json:"date"`
	StartTime         string      `json:"start_time"`
	EndTime           *string     `json:"end_time"`
	HearingType       string      `json:"hearing_type"`
	Mode              string      `json:"mode"`
	Status            string      `json:"status"`
	Location          *string     `json:"location"`
	Link              *string     `json:"link"`
	LegalCaseID       int64       `json:"legal_case_id"`
	CaseTitle         *string     `json:"case_title"`
	ResponsibleUserID *int64      `json:"responsible_user_id"`
	ResponsibleName   *string     `json:"responsible_name"`
}

func (i HearingItem) sortKey() (date.Date, int, string) { return i.Date, 3, i.StartTime }

type hearingRow struct {
	ID                int64      `db:"id"`
	LegalCaseID       int64      `db:"legal_case_id"`
	ResponsibleUserID *int64     `db:"responsible_user_id"`
	HearingType       string     `db:"hearing_type"`
	StartsAt          time.Time  `db:"starts_at"`
	EndsAt            *time.Time `db:"ends_at"`
	Mode              string     `db:"mode"`
	Location          *string    `db:"location"`
	Link              *string    `db:"link"`
	Status            string     `db:"status"`
}

// HearingTypeLabel is the pt-BR title of a hearing type.
func HearingTypeLabel(hearingType string) string {
	switch hearingType {
	case "conciliation":
		return "Audiência de conciliação/mediação"
	case "instruction":
		return "Audiência de instrução e julgamento"
	case "oral_argument":
		return "Sustentação oral"
	}

	return "Audiência"
}

func collectHearings(ctx context.Context, s Scope, start, end date.Date) ([]Item, error) {
	if !allowsCaseEvents(s) {
		return []Item{}, nil
	}
	c := caseEvents(ctx, s, "responsible_user_id")
	c.add("starts_at >= ? AND starts_at < ?", DayStart(start), DayStart(end.AddDays(1)))
	c.add("status <> 'cancelled'")
	rows, err := db.Select[hearingRow](ctx, "SELECT id, legal_case_id, responsible_user_id, hearing_type, starts_at, ends_at, mode, location, link, status FROM hearings WHERE "+c.where()+" ORDER BY starts_at", c.args...)

	return hearingItems(s, rows), err
}

func hearingItems(s Scope, rows []hearingRow) []Item {
	items := []Item{}
	for _, h := range rows {
		if _, visible := s.CaseTitles[h.LegalCaseID]; visible {
			items = append(items, hearingItem(s, h))
		}
	}

	return items
}

func hearingItem(s Scope, h hearingRow) HearingItem {
	starts := h.StartsAt.In(zone.Location)
	item := HearingItem{
		Kind: KindHearing, ID: h.ID, Title: HearingTypeLabel(h.HearingType), Area: models.AreaLaw, Date: date.Of(starts),
		StartTime: starts.Format("15:04"), HearingType: h.HearingType, Mode: h.Mode, Status: h.Status,
		Location: h.Location, Link: h.Link, LegalCaseID: h.LegalCaseID, CaseTitle: s.CaseTitle(&h.LegalCaseID),
		ResponsibleUserID: h.ResponsibleUserID, ResponsibleName: s.MemberName(h.ResponsibleUserID),
	}
	if h.EndsAt != nil {
		end := h.EndsAt.In(zone.Location).Format("15:04")
		item.EndTime = &end
	}

	return item
}
