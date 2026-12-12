package calendar

import (
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/courtcalendar"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Create renders the empty entry form.
func Create(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageCalendar()); err != nil {
		return web.Fail(err)
	}

	return renderForm(r, "create", nil, nil)
}

// Store creates a firm entry that takes effect at once and flags the deadlines
// it affects.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageCalendar()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[EntryInput]()
	if err != nil {
		return web.Fail(err)
	}
	fields, err := fieldsOf(r, in)
	if err == nil {
		_, err = courtcalendar.CreateForFirm(r, tenancy.FirmID(r), models.CurrentUser(r).ID, fields, outageOf(in))
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Entrada do calendário cadastrada.")
}

// visibleEntry loads the current revision of the route's id that the firm may
// see: a missing or another firm's entry is a 404.
func visibleEntry(r *web.Request) (models.CalendarEntry, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.CalendarEntry{}, err
	}
	entry, err := models.FindCalendarEntry(r, tenancy.FirmID(r), id)
	if errors.Is(err, sql.ErrNoRows) {
		return entry, auth.DenyAsNotFound()
	}

	return entry, err
}

// Edit renders the revision form with the entry's history.
func Edit(r *web.Request) *web.Response {
	entry, err := visibleEntry(r)
	if err == nil {
		err = auth.Authorize(r, policies.UpdateEntry(&entry))
	}
	if err != nil {
		return web.Fail(err)
	}
	history, err := entry.History(r)
	if err != nil {
		return web.Fail(err)
	}

	return renderForm(r, "edit", &entry, history)
}

// Update adds a revision; the old one stays stored and deadlines are flagged,
// never changed. A reason is required.
func Update(r *web.Request) *web.Response {
	entry, err := visibleEntry(r)
	if err == nil {
		err = auth.Authorize(r, policies.UpdateEntry(&entry))
	}
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[EntryInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := revise(r, entry, in); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Nova revisão registrada. Prazos afetados aguardam revisão em Prazos.")
}

func revise(r *web.Request, entry models.CalendarEntry, in EntryInput) error {
	reason, err := requiredReason(in.ChangeReason, "change_reason")
	if err != nil {
		return err
	}
	fields, err := fieldsOf(r, in)
	if err != nil {
		return err
	}
	_, err = courtcalendar.Revise(r, entry, models.CurrentUser(r).ID, fields, outageOf(in), reason)

	return err
}

// renderForm renders the shared entry form, used to create, revise and approve
// suggestions.
func renderForm(r *web.Request, mode string, entry *models.CalendarEntry, history []models.CalendarEntry) *web.Response {
	courts, err := models.CourtOptions(r)
	if err != nil {
		return web.Fail(err)
	}
	page := pages.CalendarForm{Firm: *tenancy.CurrentFirm(r), Mode: mode, History: entryRows(history, courts), Courts: courts}
	if entry != nil {
		row := entryRow(*entry, courts)
		page.Entry = &row
	}

	return pages.Render(r, page)
}
