package courtevents

import (
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/money"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// checked runs the checks Rust ran after validation, in its order, and returns
// the examination instant in UTC.
func (in ExaminationInput) checked(r *web.Request, current *int64) (*time.Time, error) {
	if err := linkableCase(r, in.LegalCaseID); err != nil {
		return nil, err
	}
	at, err := parseOptionalLocal("examination_at", in.ExaminationAt)
	if err != nil {
		return nil, err
	}

	return at, ensureResponsible(r, in.ResponsibleUserID, current)
}

// apply is the examination with the form's values.
func (in ExaminationInput) apply(e models.ExpertExamination, at *time.Time) models.ExpertExamination {
	e.LegalCaseID, e.ResponsibleUserID, e.ExpertName, e.Specialty = *in.LegalCaseID, in.ResponsibleUserID, in.ExpertName, in.Specialty
	e.AppointmentOrderDate, e.ExaminationAt, e.ExaminationPlace = in.AppointmentOrderDate, at, in.ExaminationPlace
	e.ReportDueOn, e.AssistantExpertName, e.FeeCents = in.ReportDueOn, in.AssistantExpertName, feeCents(in.Fee)
	e.Status, e.Notes = in.Status, in.Notes

	return e
}

// feeCents is the fee in cents; the rule already refused an unreadable amount.
func feeCents(fee *string) *int64 {
	if fee == nil {
		return nil
	}
	cents, ok := money.ParseBRL(*fee)
	if !ok {
		return nil
	}

	return &cents
}

func examinationValues(e models.ExpertExamination) db.Values {
	return db.Values{
		"legal_case_id": e.LegalCaseID, "responsible_user_id": e.ResponsibleUserID, "expert_name": e.ExpertName,
		"specialty": e.Specialty, "appointment_order_date": e.AppointmentOrderDate, "examination_at": e.ExaminationAt,
		"examination_place": e.ExaminationPlace, "report_due_on": e.ReportDueOn,
		"assistant_expert_name": e.AssistantExpertName, "fee_cents": e.FeeCents, "status": e.Status, "notes": e.Notes,
	}
}

// StoreExamination creates an expert examination.
func StoreExamination(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageCourtEvents()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ExaminationInput]()
	if err != nil {
		return web.Fail(err)
	}
	at, err := in.checked(r, nil)
	if err == nil {
		err = createExamination(r, in, at)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Perícia cadastrada.")
}

func createExamination(r *web.Request, in ExaminationInput, at *time.Time) error {
	userID := models.CurrentUser(r).ID
	row := in.apply(models.ExpertExamination{FirmID: tenancy.FirmID(r), CreatedByID: &userID}, at)
	if err := model.Create(r, &row); err != nil {
		return err
	}

	return record(r, "expert_examination.created", subjectExamination, row.ID, map[string]any{
		"legal_case_id": row.LegalCaseID, "status": row.Status, "examination_at": utc(row.ExaminationAt), "report_due_on": row.ReportDueOn,
	})
}

// utc is the instant in UTC, nil when absent.
func utc(at *time.Time) *time.Time {
	if at == nil {
		return nil
	}
	u := at.UTC()

	return &u
}

// UpdateExamination edits an expert examination.
func UpdateExamination(r *web.Request) *web.Response {
	row, err := findExamination(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[ExaminationInput]()
	if err != nil {
		return web.Fail(err)
	}
	at, err := in.checked(r, row.ResponsibleUserID)
	if err == nil {
		err = editExamination(r, row, in.apply(row, at))
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Perícia atualizada.")
}

func editExamination(r *web.Request, before, after models.ExpertExamination) error {
	fields, from := examinationChanges(before, after), before.Status
	if err := model.Update(r, &before, examinationValues(after)); err != nil {
		return err
	}

	return logEdit(r, "expert_examination", subjectExamination, after.ID, after.LegalCaseID, fields, from, after.Status)
}

// examinationChanges names the fields an edit moves; never their values.
func examinationChanges(b, a models.ExpertExamination) []string {
	return changedNames(
		change{"legal_case_id", b.LegalCaseID != a.LegalCaseID}, change{"expert_name", b.ExpertName != a.ExpertName},
		change{"specialty", differs(b.Specialty, a.Specialty)}, change{"appointment_order_date", differs(b.AppointmentOrderDate, a.AppointmentOrderDate)},
		change{"examination_at", timeDiffers(b.ExaminationAt, a.ExaminationAt)}, change{"examination_place", differs(b.ExaminationPlace, a.ExaminationPlace)},
		change{"report_due_on", differs(b.ReportDueOn, a.ReportDueOn)}, change{"assistant_expert_name", differs(b.AssistantExpertName, a.AssistantExpertName)},
		change{"fee_cents", differs(b.FeeCents, a.FeeCents)}, change{"status", b.Status != a.Status},
		change{"responsible_user_id", differs(b.ResponsibleUserID, a.ResponsibleUserID)}, change{"notes", differs(b.Notes, a.Notes)},
	)
}

// DestroyExamination deletes an expert examination.
func DestroyExamination(r *web.Request) *web.Response {
	row, err := findExamination(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := model.Delete(r, &row); err != nil {
		return web.Fail(err)
	}
	if err := record(r, "expert_examination.deleted", subjectExamination, row.ID, map[string]any{"legal_case_id": row.LegalCaseID}); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Perícia excluída.")
}

// findExamination is the firm's examination, or a 404 when it belongs to
// another firm or to a case the member may not see.
func findExamination(r *web.Request) (models.ExpertExamination, error) {
	var none models.ExpertExamination
	if err := auth.Authorize(r, policies.ManageCourtEvents()); err != nil {
		return none, err
	}
	row, err := model.Query[models.ExpertExamination]().Scope(tenancy.InCurrentFirm[models.ExpertExamination](r)).FromRoute(r, "id")
	if err != nil {
		return none, err
	}
	_, err = findCase(r, row.LegalCaseID)

	return row, err
}
