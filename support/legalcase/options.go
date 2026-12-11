package legalcase

import (
	"cmp"
	"context"
	"encoding/json"
	"slices"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
)

// ClosedCaseStatuses are no longer offered when linking a task or appointment;
// existing links keep showing their title.
var ClosedCaseStatuses = []string{"closed", "archived"}

// CaseOption is a case the viewer may see, as the agenda lists it.
type CaseOption struct {
	ID         int64   `json:"id"`
	Title      string  `json:"title"`
	CaseNumber *string `json:"case_number"`
	Status     string  `json:"status"`
}

type caseRow struct {
	ID         int64   `db:"id"`
	Title      string  `db:"title"`
	CaseNumber *string `db:"case_number"`
	Status     string  `db:"status"`
	IsSealed   bool    `db:"is_sealed"`
	SealedText *string `db:"sealed_text"`
}

// sealedText is the encrypted free text of a sealed case (ADR 0014).
type sealedText struct {
	Title      string  `json:"title"`
	CaseNumber *string `json:"case_number"`
}

// CanViewCase reports whether the viewer may see the case with this ID. It
// asks the database an existence question and loads no case column, so sealed
// text never leaves the database for a yes or no.
func (v Viewer) CanViewCase(ctx context.Context, caseID int64) (bool, error) {
	sql, args := v.VisibleCaseIDs(ctx)
	rows, err := db.Select[idRow](ctx, "SELECT legal_cases.id FROM legal_cases WHERE legal_cases.id = ? AND legal_cases.id IN ("+sql+")",
		append([]any{caseID}, args...)...)

	return len(rows) > 0, err
}

type idRow struct {
	ID int64 `db:"id"`
}

// CanViewLinked is the rule for a task or appointment: no case is visible; a
// case needs `law.cases.view` and visibility of the case itself.
func (v Viewer) CanViewLinked(ctx context.Context, caseID *int64) (bool, error) {
	if caseID == nil {
		return true, nil
	}
	if !v.CanViewCases {
		return false, nil
	}

	return v.CanViewCase(ctx, *caseID)
}

// VisibleCases lists the cases the viewer may see, sorted by title then ID.
// A sealed case shows its decrypted title, read only for a visible case.
func (v Viewer) VisibleCases(ctx context.Context) ([]CaseOption, error) {
	sql, args := v.VisibleCaseIDs(ctx)
	rows, err := db.Select[caseRow](ctx, "SELECT id, title, case_number, status, is_sealed, sealed_text FROM legal_cases WHERE id IN ("+sql+")", args...)
	if err != nil {
		return nil, err
	}

	options := make([]CaseOption, 0, len(rows))
	for _, row := range rows {
		options = append(options, optionOf(ctx, row))
	}
	sortCases(options)

	return options, nil
}

// optionOf reads the real text of a sealed case; a payload that cannot be
// read keeps the stored placeholder title instead of failing the page.
func optionOf(ctx context.Context, row caseRow) CaseOption {
	option := CaseOption{ID: row.ID, Title: row.Title, CaseNumber: row.CaseNumber, Status: row.Status}
	if !row.IsSealed || row.SealedText == nil {
		return option
	}
	text, err := crypt.DecryptString(ctx, *row.SealedText)
	if err != nil {
		return option
	}
	var sealed sealedText
	if json.Unmarshal([]byte(text), &sealed) == nil && sealed.Title != "" {
		option.Title, option.CaseNumber = sealed.Title, sealed.CaseNumber
	}

	return option
}

func sortCases(options []CaseOption) {
	slices.SortStableFunc(options, func(a, b CaseOption) int {
		return cmp.Or(cmp.Compare(strings.ToLower(a.Title), strings.ToLower(b.Title)), cmp.Compare(a.ID, b.ID))
	})
}

// IsClosed reports whether the status keeps a case out of the link picker.
func IsClosed(status string) bool {
	for _, closed := range ClosedCaseStatuses {
		if status == closed {
			return true
		}
	}

	return false
}
