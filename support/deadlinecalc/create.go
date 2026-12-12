package deadlinecalc

import (
	"context"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// New is the input of a computed deadline; the caller has already checked that
// the case and assignee belong to the firm.
type New struct {
	Title      string
	AssigneeID *int64
	Request    deadlines.Request
}

// Create computes a deadline with the engine and stores it with its
// calculation trail, logging to the activity log. A background job passes a nil
// actor (the Domicílio's tacit ciência, #82): same engine, same calendar, same
// log row with a NULL user.
func Create(ctx context.Context, c *models.LegalCase, actorID *int64, in New) (models.Deadline, error) {
	calc, err := CalculateOrInvalid(ctx, c.FirmID, in.Request)
	if err != nil {
		return models.Deadline{}, err
	}
	row := newRow(c, in, calc)
	if err := model.Create(ctx, &row); err != nil {
		return models.Deadline{}, err
	}
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &row.FirmID, UserID: actorID, Action: "deadline.created", SubjectType: "deadline", SubjectID: &row.ID,
		Metadata: map[string]any{
			"legal_case_id": row.LegalCaseID, "fatal_deadline": row.FatalDeadline, "soft_deadline": row.SoftDeadline,
			"workflow_status": row.Workflow(), "rule_version": calc.RuleVersion, "calendar_entries": calc.CalendarEntries,
		},
	})

	return row, err
}

func newRow(c *models.LegalCase, in New, calc deadlines.Calculation) models.Deadline {
	req := in.Request
	status := models.InitialWorkflow(in.AssigneeID)
	row := models.Deadline{
		FirmID: c.FirmID, LegalCaseID: c.ID, AssigneeID: in.AssigneeID, WorkflowStatus: &status,
		Kind: KindName(req.Kind), Title: in.Title, PublicationDate: calc.PublicationDate,
		SoftDeadline: calc.SoftDate, FatalDeadline: calc.FatalDate, TriggerKind: &req.TriggerKind,
		TriggerDate: &req.TriggerDate, Length: &req.Length, Unit: &req.Unit, SoftOffsetDays: req.SoftOffsetDays,
		Calculation: &db.JSON[deadlines.Calculation]{V: calc},
	}
	if req.TriggerKind == deadlines.Availability {
		row.AvailabilityDate = &req.TriggerDate
	}
	setOptionals(&row, req)

	return row
}

// setOptionals fills the columns that stay NULL on most deadlines.
func setOptionals(row *models.Deadline, req deadlines.Request) {
	if ref, ok := req.Court.Code(); ok {
		row.CourtRef = &ref
	}
	if req.DoubledReason != "" {
		row.DoubledReason = &req.DoubledReason
	}
	if req.Kind == deadlines.Substantive {
		nature := req.SubstantiveNature.OrDefault()
		row.SubstantiveNature = &nature
	}
	if req.Alternate != nil {
		row.AlternateTriggerKind, row.AlternateTriggerDate = &req.Alternate.Kind, &req.Alternate.Date
	}
}

// AddAlternateTrigger adds the portal intimation of the same act to an open
// DJEN deadline (#103 F3, filled by the Domicílio, #82) and recomputes it: the
// earlier of the two fatal dates is adopted, so the date can only stay or move
// earlier. It returns false and changes nothing when the deadline is closed,
// already has a portal date, predates the engine, or the engine refuses the
// pair.
func AddAlternateTrigger(ctx context.Context, d *models.Deadline, alt deadlines.AlternateTrigger, actorID *int64) (bool, error) {
	if !d.IsOpen() || d.AlternateTriggerKind != nil {
		return false, nil
	}
	req, ok := RequestFor(d)
	if !ok {
		return false, nil
	}
	req.Alternate = &alt
	calc, ok, err := tryCalculate(ctx, d.FirmID, req)
	if !ok || err != nil {
		return false, err
	}
	err = storeAlternate(ctx, d, alt, calc, actorID)

	return err == nil, err
}

func storeAlternate(ctx context.Context, d *models.Deadline, alt deadlines.AlternateTrigger, calc deadlines.Calculation, actorID *int64) error {
	previous := d.FatalDeadline
	if err := model.Update(ctx, d, alternateValues(d, calc, alt)); err != nil {
		return err
	}

	return logDeadline(ctx, d, actorID, "deadline.alternate_trigger_added", map[string]any{
		"legal_case_id": d.LegalCaseID, "previous_fatal_deadline": previous, "fatal_deadline": d.FatalDeadline,
		"rule_version": calc.RuleVersion,
	})
}

// tryCalculate runs the engine; false means the engine refused the request.
func tryCalculate(ctx context.Context, firmID int64, req deadlines.Request) (deadlines.Calculation, bool, error) {
	calendar, err := CalendarFor(ctx, firmID, req)
	if err != nil {
		return deadlines.Calculation{}, false, err
	}
	calc, refused := calendar.Calculate(req)

	return calc, refused == nil, nil
}

func alternateValues(d *models.Deadline, calc deadlines.Calculation, alt deadlines.AlternateTrigger) db.Values {
	publication := calc.PublicationDate
	if publication == nil {
		publication = d.PublicationDate
	}

	return db.Values{
		"fatal_deadline": calc.FatalDate, "soft_deadline": calc.SoftDate, "publication_date": publication,
		"alternate_trigger_kind": alt.Kind, "alternate_trigger_date": alt.Date,
		"calculation": db.JSON[deadlines.Calculation]{V: calc},
	}
}

// MarkCompleted marks the deadline cumprido and logs deadline.completed (#24).
// Since #29 only the double-check calls it from the UI. A cancelled deadline
// (#91) is closed and never becomes cumprido.
func MarkCompleted(ctx context.Context, d *models.Deadline, actorID int64) error {
	if !d.IsOpen() {
		return nil
	}
	err := model.Update(ctx, d, db.Values{"completed_at": time.Now().UTC(), "workflow_status": string(models.WorkflowCompleted)})
	if err != nil {
		return err
	}

	return logDeadline(ctx, d, &actorID, "deadline.completed", map[string]any{"legal_case_id": d.LegalCaseID})
}

func logDeadline(ctx context.Context, d *models.Deadline, actorID *int64, action string, meta map[string]any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &d.FirmID, UserID: actorID, Action: action, SubjectType: "deadline", SubjectID: &d.ID, Metadata: meta,
	})

	return err
}
