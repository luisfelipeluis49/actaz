// Package deadlinecalc stores and recalculates deadlines with the engine in
// support/deadlines: it rebuilds a request from a stored row, loads the
// court's calendar, runs the engine and turns rule violations into form errors.
package deadlinecalc

import (
	"context"
	"errors"

	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// Procedural and Substantive are the stored kind names.
const (
	kindProcedural  = "procedural"
	kindSubstantive = "substantive"
)

// KindName is the stored name of a deadline kind.
func KindName(kind deadlines.Kind) string {
	if kind == deadlines.Substantive {
		return kindSubstantive
	}

	return kindProcedural
}

// CalendarFor is the calendar a request needs, loaded from the request's
// CalendarFrom: earlier than the trigger for a backward deadline (#103, F4) or
// an earlier portal trigger (#103, F3). Use it for every calculation.
func CalendarFor(ctx context.Context, firmID int64, req deadlines.Request) (*deadlines.CourtCalendar, error) {
	return models.LoadCourtCalendar(ctx, firmID, req.Court, req.CalendarFrom())
}

// RequestFor rebuilds the engine request from a stored deadline, or false for
// rows created before the engine (#24).
func RequestFor(d *models.Deadline) (deadlines.Request, bool) {
	kind, ok := storedKind(d.Kind)
	if !ok || d.TriggerKind == nil || d.TriggerDate == nil || d.Length == nil || *d.Length < 0 || d.Unit == nil {
		return deadlines.Request{}, false
	}
	req := deadlines.Request{
		Kind: kind, TriggerKind: *d.TriggerKind, TriggerDate: *d.TriggerDate, Length: *d.Length, Unit: *d.Unit,
		SoftOffsetDays: max(d.SoftOffsetDays, 0), Court: parseCourt(d.CourtRef),
	}
	optionalInputs(&req, d)

	return req, true
}

// optionalInputs copies the inputs a deadline may leave empty.
func optionalInputs(req *deadlines.Request, d *models.Deadline) {
	if d.DoubledReason != nil {
		req.DoubledReason = *d.DoubledReason
	}
	if d.SubstantiveNature != nil {
		req.SubstantiveNature = *d.SubstantiveNature
	}
	if d.AlternateTriggerKind != nil && d.AlternateTriggerDate != nil {
		req.Alternate = &deadlines.AlternateTrigger{Kind: *d.AlternateTriggerKind, Date: *d.AlternateTriggerDate}
	}
}

func storedKind(name string) (deadlines.Kind, bool) {
	switch name {
	case kindProcedural:
		return deadlines.Procedural, true
	case kindSubstantive:
		return deadlines.Substantive, true
	}

	return "", false
}

func parseCourt(ref *string) courtref.Ref {
	if ref == nil {
		return courtref.Ref{}
	}
	parsed, _ := courtref.Parse(*ref)

	return parsed
}

// CourtFor is the court of a deadline: the explicit J.TR reference, or the one
// embedded in the case's CNJ number (read through the case text, since a sealed
// case's number is encrypted, #28).
func CourtFor(explicit *string, c *models.LegalCase) courtref.Ref {
	if explicit != nil {
		if ref, ok := courtref.Parse(*explicit); ok {
			return ref
		}
	}
	if number := legalcase.TextOf(c).CaseNumber; number != nil {
		if ref, ok := courtref.Parse(*number); ok {
			return ref
		}
	}

	return courtref.Ref{}
}

// CalculateOrInvalid runs the engine and turns a rule violation into a pt-BR
// validation error on the matching form field.
func CalculateOrInvalid(ctx context.Context, firmID int64, req deadlines.Request) (deadlines.Calculation, error) {
	calendar, err := CalendarFor(ctx, firmID, req)
	if err != nil {
		return deadlines.Calculation{}, err
	}
	calc, err := calendar.Calculate(req)
	var refusal deadlines.Error
	if errors.As(err, &refusal) {
		return calc, invalid(fieldFor(refusal), string(refusal))
	}

	return calc, err
}

func fieldFor(e deadlines.Error) string {
	switch e {
	case deadlines.ErrProceduralRequiresBusinessDays, deadlines.ErrSubstantiveRequiresCalendar:
		return "unit"
	case deadlines.ErrDoublingRequiresProcedural:
		return "doubled_reason"
	case deadlines.ErrInvalidAlternateTrigger:
		return "alternate_trigger_kind"
	case deadlines.ErrInvalidBackwardDeadline:
		return "trigger_kind"
	case deadlines.ErrInvalidLength:
		return "length"
	}

	return "trigger_date"
}

func invalid(field, message string) error {
	return &web.InputError{Fields: validation.Errors{{Field: field, Messages: []string{message}}}}
}

// Invalid is a validation error on one field, for callers that refuse a change
// the same way the engine does.
func Invalid(field, message string) error { return invalid(field, message) }
