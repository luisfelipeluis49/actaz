package courtevents

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

const clockFormat = "15:04"

func hearingView(h models.Hearing, l labels) pages.HearingView {
	starts := h.StartsAt.In(zone.Location)
	title, number := l.caseOf(h.LegalCaseID)
	v := pages.HearingView{
		ID: h.ID, LegalCaseID: h.LegalCaseID, CaseTitle: title, CaseNumber: number, HearingType: h.HearingType, Mode: h.Mode,
		Status: h.Status, Date: date.Of(starts), StartTime: starts.Format(clockFormat), StartsLocal: starts.Format(localFormat),
		Location: h.Location, Link: h.Link, OutcomeNotes: h.OutcomeNotes, ResponsibleUserID: h.ResponsibleUserID,
		ResponsibleName: l.member(h.ResponsibleUserID),
	}
	if h.EndsAt != nil {
		ends := h.EndsAt.In(zone.Location)
		end, local := ends.Format(clockFormat), ends.Format(localFormat)
		v.EndTime, v.EndsLocal = &end, &local
	}

	return v
}

func examinationView(e models.ExpertExamination, l labels) pages.ExaminationView {
	title, number := l.caseOf(e.LegalCaseID)
	v := pages.ExaminationView{
		ID: e.ID, LegalCaseID: e.LegalCaseID, CaseTitle: title, CaseNumber: number, ExpertName: e.ExpertName, Specialty: e.Specialty,
		AppointmentOrderDate: e.AppointmentOrderDate, ExaminationPlace: e.ExaminationPlace, ReportDueOn: e.ReportDueOn,
		AssistantExpertName: e.AssistantExpertName, FeeCents: e.FeeCents, Currency: e.Currency, Status: e.Status, Notes: e.Notes,
		ResponsibleUserID: e.ResponsibleUserID, ResponsibleName: l.member(e.ResponsibleUserID),
	}
	if e.ExaminationAt != nil {
		at := e.ExaminationAt.In(zone.Location)
		day, clock, local := date.Of(at), at.Format(clockFormat), at.Format(localFormat)
		v.ExaminationDate, v.ExaminationTime, v.ExaminationLocal = &day, &clock, &local
	}

	return v
}

func hearingViews(rows []models.Hearing, l labels) []pages.HearingView {
	views := make([]pages.HearingView, 0, len(rows))
	for _, h := range rows {
		views = append(views, hearingView(h, l))
	}

	return views
}

func examinationViews(rows []models.ExpertExamination, l labels) []pages.ExaminationView {
	views := make([]pages.ExaminationView, 0, len(rows))
	for _, e := range rows {
		views = append(views, examinationView(e, l))
	}

	return views
}
