package agenda

import (
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	support "github.com/luisfelipeluis49/actaz/support/agenda"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// period returns the start and end as UTC instants. An all-day appointment
// covers its local days from 00:00 to 23:59. The end must come after the start,
// compared on the wall-clock values the member typed.
func (f AppointmentForm) period() (time.Time, time.Time, *web.Response) {
	starts, err := time.ParseInLocation(localDateTime, f.StartsAt, support.Location())
	if err != nil {
		return time.Time{}, time.Time{}, web.Invalid("starts_at", invalidMoment)
	}
	ends, err := time.ParseInLocation(localDateTime, f.EndsAt, support.Location())
	if err != nil {
		return time.Time{}, time.Time{}, web.Invalid("ends_at", invalidMoment)
	}
	if f.AllDay {
		starts = time.Date(starts.Year(), starts.Month(), starts.Day(), 0, 0, 0, 0, starts.Location())
		ends = time.Date(ends.Year(), ends.Month(), ends.Day(), 23, 59, 0, 0, ends.Location())
	}
	if !ends.After(starts) {
		return time.Time{}, time.Time{}, web.Invalid("ends_at", "O término deve ser depois do início.")
	}

	return starts.UTC(), ends.UTC(), nil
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
	starts, ends, refusal := form.period()
	if refusal == nil {
		refusal = refuseAppointmentLinks(r, form)
	}

	return starts, ends, refusal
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

	return record(r, "appointment.created", "Appointment", row.ID, appointmentMetadata(row))
}

func appointmentMetadata(a models.Appointment) map[string]any {
	return map[string]any{
		"area": a.Area, "starts_at": a.StartsAt.UTC(), "ends_at": a.EndsAt.UTC(),
		"responsible_user_id": a.ResponsibleUserID, "legal_case_id": a.LegalCaseID,
	}
}

func findAppointment(r *web.Request) (models.Appointment, error) {
	if err := auth.Authorize(r, policies.ManageAgenda()); err != nil {
		return models.Appointment{}, err
	}
	row, err := model.Query[models.Appointment]().Scope(tenancy.InCurrentFirm[models.Appointment](r)).FromRoute(r, "id")
	if err != nil {
		return row, err
	}

	return row, auth.Authorize(r, policies.ManageAppointment(&row))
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

	return record(r, "appointment.updated", "Appointment", row.ID, appointmentMetadata(row))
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
	meta := map[string]any{"title": row.Title, "starts_at": row.StartsAt.UTC()}
	if err := record(r, "appointment.deleted", "Appointment", row.ID, meta); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Compromisso excluído.")
}
