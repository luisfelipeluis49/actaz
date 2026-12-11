package agenda

import (
	"errors"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// periodError is a bad appointment period: the form field to blame and why.
type periodError struct{ field, message string }

func (e periodError) Error() string { return e.field + ": " + e.message }

// parseLocal reads a `datetime-local` value as São Paulo wall-clock time.
func parseLocal(field, value string) (time.Time, error) {
	t, err := time.ParseInLocation(localDateTime, value, zone.Location)
	if err != nil {
		return t, periodError{field, invalidMoment}
	}

	return t, nil
}

// period returns the start and end as UTC instants. An all-day appointment
// covers its local days, from 00:00 of the first to 23:59 of the last. The end
// must come after the start; both are compared on the wall-clock values the
// member typed (after the all-day widening), before conversion to UTC.
func (f AppointmentForm) period() (time.Time, time.Time, error) {
	starts, err := parseLocal("starts_at", f.StartsAt)
	if err != nil {
		return starts, starts, err
	}
	ends, err := parseLocal("ends_at", f.EndsAt)
	if err != nil {
		return starts, ends, err
	}
	if f.AllDay {
		starts = time.Date(starts.Year(), starts.Month(), starts.Day(), 0, 0, 0, 0, starts.Location())
		ends = time.Date(ends.Year(), ends.Month(), ends.Day(), 23, 59, 0, 0, ends.Location())
	}
	if !ends.After(starts) {
		return starts, ends, periodError{"ends_at", "O término deve ser depois do início."}
	}

	return starts.UTC(), ends.UTC(), nil
}

// invalidPeriod maps a period error to its 422 at the edge.
func invalidPeriod(err error) *web.Response {
	var bad periodError
	if errors.As(err, &bad) {
		return web.Invalid(bad.field, bad.message)
	}

	return web.Fail(err)
}

func refuseAppointmentLinks(r *web.Request, form AppointmentForm) *web.Response {
	return firstRefusal(
		func() *web.Response { return ensureMember(r, form.ResponsibleUserID, "responsible_user_id") },
		func() *web.Response { return ensureLinkableCase(r, form.LegalCaseID) },
	)
}

// StoreAppointment creates an appointment, stored in UTC.
func StoreAppointment(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageAgenda()); err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[AppointmentForm]()
	if err != nil {
		return web.Fail(err)
	}
	starts, ends, refusal := checkedPeriod(r, form)
	if refusal != nil {
		return refusal
	}
	if err := createAppointment(r, form, starts, ends); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Compromisso criado.")
}

// checkedPeriod validates the period and the links, in the order Rust did.
func checkedPeriod(r *web.Request, form AppointmentForm) (time.Time, time.Time, *web.Response) {
	starts, ends, err := form.period()
	if err != nil {
		return starts, ends, invalidPeriod(err)
	}

	return starts, ends, refuseAppointmentLinks(r, form)
}

func createAppointment(r *web.Request, form AppointmentForm, starts, ends time.Time) error {
	userID := models.CurrentUser(r).ID
	row := models.Appointment{
		FirmID: tenancy.FirmID(r), LegalCaseID: form.LegalCaseID, ResponsibleUserID: form.ResponsibleUserID,
		CreatedByID: &userID, Area: form.Area, Title: form.Title, StartsAt: starts, EndsAt: ends,
		AllDay: form.AllDay, Location: form.Location, Notes: form.Notes,
	}
	if err := model.Create(r, &row); err != nil {
		return err
	}

	return record(r, appointmentCreated, subjectAppointment, row.ID, appointmentMetadata(row))
}

func appointmentMetadata(a models.Appointment) appointmentMeta {
	return appointmentMeta{
		Area: a.Area, StartsAt: a.StartsAt.UTC(), EndsAt: a.EndsAt.UTC(),
		ResponsibleUserID: a.ResponsibleUserID, LegalCaseID: a.LegalCaseID,
	}
}

func findAppointment(r *web.Request) (models.Appointment, error) {
	return findOwned(r, policies.OwnAppointment)
}

// UpdateAppointment edits an appointment.
func UpdateAppointment(r *web.Request) *web.Response {
	row, err := findAppointment(r)
	if err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[AppointmentForm]()
	if err != nil {
		return web.Fail(err)
	}
	starts, ends, refusal := checkedPeriod(r, form)
	if refusal != nil {
		return refusal
	}
	if err := editAppointment(r, row, appointmentValues(form, starts, ends)); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Compromisso atualizado.")
}

func editAppointment(r *web.Request, row models.Appointment, values db.Values) error {
	if err := model.Update(r, &row, values); err != nil {
		return err
	}

	return record(r, appointmentUpdated, subjectAppointment, row.ID, appointmentMetadata(row))
}

func appointmentValues(f AppointmentForm, starts, ends time.Time) db.Values {
	return db.Values{
		"legal_case_id": f.LegalCaseID, "responsible_user_id": f.ResponsibleUserID, "area": f.Area, "title": f.Title,
		"starts_at": starts, "ends_at": ends, "all_day": f.AllDay, "location": f.Location, "notes": f.Notes,
	}
}

// DestroyAppointment deletes an appointment and logs its title and start.
func DestroyAppointment(r *web.Request) *web.Response {
	row, err := findAppointment(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := model.Delete(r, &row); err != nil {
		return web.Fail(err)
	}
	meta := appointmentDeletedMeta{Title: row.Title, StartsAt: row.StartsAt.UTC()}
	if err := record(r, appointmentDeleted, subjectAppointment, row.ID, meta); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Compromisso excluído.")
}
