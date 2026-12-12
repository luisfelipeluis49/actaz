package courtevents

import (
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// hearingTimes are the start and the optional end as UTC instants.
type hearingTimes struct {
	starts time.Time
	ends   *time.Time
}

// period reads the times; the end, when given, must come after the start.
func (in HearingInput) period() (hearingTimes, error) {
	starts, err := parseLocal("starts_at", in.StartsAt)
	if err != nil {
		return hearingTimes{}, err
	}
	ends, err := parseOptionalLocal("ends_at", in.EndsAt)
	if err != nil {
		return hearingTimes{}, err
	}
	if ends != nil && !ends.After(starts) {
		return hearingTimes{}, refuse("ends_at", "O término deve ser depois do início.")
	}

	return hearingTimes{starts: starts, ends: ends}, nil
}

// checkMode: in person needs a place, virtual a link, hybrid at least one.
func (in HearingInput) checkMode() error {
	switch {
	case in.Mode == "in_person" && in.Location == nil:
		return refuse("location", "Informe o local da audiência presencial.")
	case in.Mode == "virtual" && in.Link == nil:
		return refuse("link", "Informe o link da audiência virtual.")
	case in.Mode == "hybrid" && in.Location == nil && in.Link == nil:
		return refuse("location", "Informe o local, o link ou ambos para a audiência híbrida.")
	}

	return nil
}

// checked runs the checks Rust ran after validation, in its order.
func (in HearingInput) checked(r *web.Request, current *int64) (hearingTimes, error) {
	if err := linkableCase(r, in.LegalCaseID); err != nil {
		return hearingTimes{}, err
	}
	times, err := in.period()
	if err != nil {
		return times, err
	}
	if err := in.checkMode(); err != nil {
		return times, err
	}

	return times, ensureResponsible(r, in.ResponsibleUserID, current)
}

// apply is the hearing with the form's values.
func (in HearingInput) apply(h models.Hearing, t hearingTimes) models.Hearing {
	h.LegalCaseID, h.ResponsibleUserID, h.HearingType = *in.LegalCaseID, in.ResponsibleUserID, in.HearingType
	h.StartsAt, h.EndsAt, h.Mode = t.starts, t.ends, in.Mode
	h.Location, h.Link, h.Status, h.OutcomeNotes = in.Location, in.Link, in.Status, in.OutcomeNotes

	return h
}

func hearingValues(h models.Hearing) db.Values {
	return db.Values{
		"legal_case_id": h.LegalCaseID, "responsible_user_id": h.ResponsibleUserID, "hearing_type": h.HearingType,
		"starts_at": h.StartsAt, "ends_at": h.EndsAt, "mode": h.Mode, "location": h.Location, "link": h.Link,
		"status": h.Status, "outcome_notes": h.OutcomeNotes,
	}
}

// StoreHearing creates a hearing, stored in UTC.
func StoreHearing(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageCourtEvents()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[HearingInput]()
	if err != nil {
		return web.Fail(err)
	}
	times, err := in.checked(r, nil)
	if err == nil {
		err = createHearing(r, in, times)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Audiência cadastrada.")
}

func createHearing(r *web.Request, in HearingInput, t hearingTimes) error {
	userID := models.CurrentUser(r).ID
	row := in.apply(models.Hearing{FirmID: tenancy.FirmID(r), CreatedByID: &userID}, t)
	if err := model.Create(r, &row); err != nil {
		return err
	}

	return record(r, "hearing.created", subjectHearing, row.ID, map[string]any{
		"legal_case_id": row.LegalCaseID, "hearing_type": row.HearingType, "mode": row.Mode,
		"status": row.Status, "starts_at": row.StartsAt.UTC(),
	})
}

// UpdateHearing edits a hearing.
func UpdateHearing(r *web.Request) *web.Response {
	row, err := findHearing(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[HearingInput]()
	if err != nil {
		return web.Fail(err)
	}
	times, err := in.checked(r, row.ResponsibleUserID)
	if err == nil {
		err = editHearing(r, row, in.apply(row, times))
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Audiência atualizada.")
}

func editHearing(r *web.Request, before, after models.Hearing) error {
	fields, from := hearingChanges(before, after), before.Status
	if err := model.Update(r, &before, hearingValues(after)); err != nil {
		return err
	}

	return logEdit(r, "hearing", subjectHearing, after.ID, after.LegalCaseID, fields, from, after.Status)
}

// hearingChanges names the fields an edit moves, in the order Rust listed them.
func hearingChanges(before, after models.Hearing) []string {
	return changedNames(
		change{"legal_case_id", before.LegalCaseID != after.LegalCaseID}, change{"hearing_type", before.HearingType != after.HearingType},
		change{"starts_at", !before.StartsAt.Equal(after.StartsAt)}, change{"ends_at", timeDiffers(before.EndsAt, after.EndsAt)},
		change{"mode", before.Mode != after.Mode}, change{"location", differs(before.Location, after.Location)},
		change{"link", differs(before.Link, after.Link)}, change{"status", before.Status != after.Status},
		change{"responsible_user_id", differs(before.ResponsibleUserID, after.ResponsibleUserID)},
		change{"outcome_notes", differs(before.OutcomeNotes, after.OutcomeNotes)},
	)
}

// DestroyHearing deletes a hearing.
func DestroyHearing(r *web.Request) *web.Response {
	row, err := findHearing(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := model.Delete(r, &row); err != nil {
		return web.Fail(err)
	}
	meta := map[string]any{"legal_case_id": row.LegalCaseID, "starts_at": row.StartsAt.UTC()}
	if err := record(r, "hearing.deleted", subjectHearing, row.ID, meta); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Audiência excluída.")
}

// findHearing is the firm's hearing, or a 404 when it belongs to another firm
// or to a case the member may not see.
func findHearing(r *web.Request) (models.Hearing, error) {
	var none models.Hearing
	if err := auth.Authorize(r, policies.ManageCourtEvents()); err != nil {
		return none, err
	}
	row, err := model.Query[models.Hearing]().Scope(tenancy.InCurrentFirm[models.Hearing](r)).FromRoute(r, "id")
	if err != nil {
		return none, err
	}
	_, err = findCase(r, row.LegalCaseID)

	return row, err
}
