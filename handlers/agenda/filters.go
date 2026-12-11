// Package agenda serves the shared Agenda & Tasks board and the writes behind
// it (tasks and appointments), for the CRM, Jurídico and ADM areas.
package agenda

import (
	"strconv"

	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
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

// Rules limits the choices as the Rust query struct did.
func (f *Filters) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Area, rule.In("all", "crm", "law", "adm")),
		rule.Field(&f.View, rule.In("board", "week", "list")),
		rule.Field(&f.Assignee, rule.Max(20)),
	)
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

func orDefault(value *string, fallback string) string {
	if value == nil {
		return fallback
	}

	return *value
}
