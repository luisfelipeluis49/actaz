package calendar

import (
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/courtcalendar"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Suggestions renders the inbox of imported and unverified seeded entries the
// firm has not decided on yet.
func Suggestions(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewCalendar()); err != nil {
		return web.Fail(err)
	}
	courts, err := models.CourtOptions(r)
	if err != nil {
		return web.Fail(err)
	}
	pending, err := models.PendingSuggestions(r, tenancy.FirmID(r))
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, pages.CalendarSuggestions{
		Firm: *tenancy.CurrentFirm(r), Suggestions: entryRows(pending, courts),
		CanManage: auth.Authorize(r, policies.ManageCalendar()) == nil,
	})
}

// reviewable loads a suggestion the member may approve or reject.
func reviewable(r *web.Request) (models.CalendarEntry, error) {
	entry, err := visibleEntry(r)
	if err == nil {
		err = auth.Authorize(r, policies.ReviewSuggestion(&entry))
	}

	return entry, err
}

// ApprovalForm is the entry form prefilled from the suggestion, so the reviewer
// can fix scope, type and records before approving.
func ApprovalForm(r *web.Request) *web.Response {
	entry, err := reviewable(r)
	if err != nil {
		return web.Fail(err)
	}

	return renderForm(r, "approve", &entry, nil)
}

// Approve approves the suggestion for this firm only; a global suggestion stays
// untouched for every other firm.
func Approve(r *web.Request) *web.Response {
	entry, err := reviewable(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[EntryInput]()
	if err != nil {
		return web.Fail(err)
	}
	fields, err := fieldsOf(r, in)
	if err == nil {
		_, err = courtcalendar.Approve(r, entry, tenancy.FirmID(r), models.CurrentUser(r).ID, fields, outageOf(in))
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(suggestionsPath).With("status", "Sugestão aprovada para o escritório.")
}

// Reject records that the firm will not use the suggestion. Nothing is applied.
func Reject(r *web.Request) *web.Response {
	entry, err := reviewable(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ReasonInput]()
	if err != nil {
		return web.Fail(err)
	}
	if _, err := courtcalendar.Reject(r, entry, tenancy.FirmID(r), models.CurrentUser(r).ID, trimmed(in.Reason)); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(suggestionsPath).With("status", "Sugestão rejeitada.")
}

// trimmed is the note without surrounding blanks, or nil when it is empty.
func trimmed(note *string) *string {
	if note == nil {
		return nil
	}
	text := strings.TrimSpace(*note)
	if text == "" {
		return nil
	}

	return &text
}
