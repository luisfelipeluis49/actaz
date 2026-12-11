// Package agenda serves the shared Agenda & Tasks board and the writes behind
// it (tasks and appointments), for the CRM, Jurídico and ADM areas.
package agenda

import (
	"strconv"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
)

// Filters is the board's query string. Every field is optional.
type Filters struct {
	Area        *string    `json:"area"`
	View        *string    `json:"view"`
	Assignee    *string    `json:"assignee"`
	From        *date.Date `json:"from"`
	To          *date.Date `json:"to"`
	LegalCaseID *int64     `json:"legal_case_id"`
	Week        *date.Date `json:"week"`
}

// view is how the board is laid out.
type view string

const (
	viewBoard view = "board"
	viewWeek  view = "week"
	viewList  view = "list"
)

// areaAll is the area filter that keeps every area.
const areaAll = "all"

// areaOr reads the area filter. The query string is lenient (Laravel Go binds
// it without rules), so an unknown value falls back to the board's own area
// instead of failing; the Rust app answered 422 (agenda-gaps.md).
func (f Filters) areaOr(routeArea models.Area) string {
	if f.Area != nil {
		switch models.Area(*f.Area) {
		case models.AreaCRM, models.AreaLaw, models.AreaADM, areaAll:
			return *f.Area
		}
	}

	return string(routeArea)
}

// layout reads the view filter; an unknown value is the board.
func (f Filters) layout() view {
	if f.View != nil {
		switch v := view(*f.View); v {
		case viewWeek, viewList:
			return v
		}
	}

	return viewBoard
}

// assigneeID reads `me` as the viewer and any other value as a member ID.
func (f Filters) assigneeID(userID int64) *int64 {
	if f.Assignee == nil {
		return nil
	}
	if *f.Assignee == "me" {
		return &userID
	}
	id, err := strconv.ParseInt(*f.Assignee, 10, 64)
	if err != nil {
		return nil
	}

	return &id
}
