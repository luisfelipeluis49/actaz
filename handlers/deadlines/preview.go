package deadlines

import (
	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const defaultSoftOffset = 2

// PreviewQuery is lenient: a half-filled form yields {"ready": false} instead
// of an error.
type PreviewQuery struct {
	LegalCaseID          *int64     `json:"legal_case_id"`
	Kind                 *string    `json:"kind"`
	TriggerKind          *string    `json:"trigger_kind"`
	TriggerDate          *date.Date `json:"trigger_date"`
	Length               *int       `json:"length"`
	Unit                 *string    `json:"unit"`
	DoubledReason        *string    `json:"doubled_reason"`
	SubstantiveNature    *string    `json:"substantive_nature"`
	AlternateTriggerKind *string    `json:"alternate_trigger_kind"`
	AlternateTriggerDate *date.Date `json:"alternate_trigger_date"`
	PersonalIntimation   *bool      `json:"personal_intimation"`
	CourtRef             *string    `json:"court_ref"`
	SoftOffsetDays       *int       `json:"soft_offset_days"`
}

// ready reports whether every field the engine needs was given.
func (q PreviewQuery) ready() bool {
	return q.LegalCaseID != nil && q.Kind != nil && q.TriggerKind != nil && q.TriggerDate != nil && q.Length != nil && q.Unit != nil
}

// Preview is the live calculation trail for the creation form. Read-only:
// nothing is stored.
func Preview(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.CreateDeadline()); err != nil {
		return web.Fail(err)
	}
	q, err := r.Query[PreviewQuery]()
	if err != nil {
		return web.Fail(err)
	}
	if !q.ready() {
		return web.JSON(map[string]any{"ready": false})
	}
	body, err := preview(r, q)
	if err != nil {
		return web.Fail(err)
	}

	return web.JSON(body)
}

func preview(r *web.Request, q PreviewQuery) (map[string]any, error) {
	c, err := legalcase.FindVisible(r, *q.LegalCaseID)
	if err != nil {
		return nil, err
	}
	explicit := explicitCourt(q.CourtRef)
	if problem := previewProblem(q, explicit); problem != "" {
		return map[string]any{"ready": true, "error": problem}, nil
	}
	in := q.input()
	court := deadlinecalc.CourtFor(explicit, c)
	alt, _ := alternateTrigger(q.AlternateTriggerKind, q.AlternateTriggerDate)
	if msg := stfChannelError(court, deadlines.TriggerKind(in.TriggerKind), alt, q.PersonalIntimation != nil && *q.PersonalIntimation); msg != "" {
		return map[string]any{"ready": true, "court_ref": codeOf(court), "error": msg}, nil
	}

	return calculate(r, requestOf(in, court, alt), court)
}

// previewProblem is the reason the form cannot be calculated yet, empty when it can.
func previewProblem(q PreviewQuery, explicit *string) string {
	if explicit != nil && courtOf(explicit) == nil {
		return msgCourtRef
	}
	if _, refusal := alternateTrigger(q.AlternateTriggerKind, q.AlternateTriggerDate); refusal != nil {
		return refusal.message
	}
	if *q.Length <= 0 || *q.Length > deadlines.MaxLength || q.softOffset() > 30 {
		return "Revise a duração e a antecedência do prazo interno."
	}

	return ""
}

func (q PreviewQuery) softOffset() int {
	if q.SoftOffsetDays == nil {
		return defaultSoftOffset
	}

	return *q.SoftOffsetDays
}

// input is the creation form the query stands for.
func (q PreviewQuery) input() StoreInput {
	offset := q.softOffset()

	return StoreInput{
		Kind: *q.Kind, TriggerKind: *q.TriggerKind, TriggerDate: q.TriggerDate, Length: q.Length, Unit: *q.Unit,
		DoubledReason: q.DoubledReason, SubstantiveNature: q.SubstantiveNature, SoftOffsetDays: &offset,
	}
}

func calculate(r *web.Request, req deadlines.Request, court courtRefValue) (map[string]any, error) {
	calendar, err := deadlinecalc.CalendarFor(r, tenancy.FirmID(r), req)
	if err != nil {
		return nil, err
	}
	calc, refused := calendar.Calculate(req)
	if refused != nil {
		return map[string]any{"ready": true, "error": refused.Error()}, nil
	}

	return map[string]any{"ready": true, "court_ref": codeOf(court), "calculation": calc}, nil
}
