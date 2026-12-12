package deadlinecalc

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// RecalculateForEntryChange recomputes the open deadlines a calendar change can
// affect and proposes, never applies, any new fatal date. Affected deadlines
// are open, have stored engine inputs, belong to the entry's firm (every firm
// for a global entry), have a court the entry's scope can match, and have a
// window (trigger to fatal date, either way round) that intersects the old or
// new revision's dates. It returns the number of reviews created.
func RecalculateForEntryChange(ctx context.Context, previous *models.CalendarEntry, current models.CalendarEntry, actorID *int64) (int, error) {
	if current.Status == models.EntrySuggested || current.Status == models.EntryRejected {
		return 0, nil
	}
	rows, err := affectedDeadlines(ctx, previous, current)
	if err != nil {
		return 0, err
	}
	court, err := entryCourt(ctx, current)
	if err != nil {
		return 0, err
	}

	return proposeAll(ctx, rows, current, func(d models.Deadline) bool {
		return scopeCanMatch(current, previous, court, parseCourt(d.CourtRef))
	}, actorID)
}

func proposeAll(ctx context.Context, rows []models.Deadline, entry models.CalendarEntry, inScope func(models.Deadline) bool, actorID *int64) (int, error) {
	created := 0
	for _, d := range rows {
		if !inScope(d) {
			continue
		}
		made, err := propose(ctx, &d, entry, actorID)
		created += btoi(made)
		if err != nil {
			return created, err
		}
	}

	return created, nil
}

func btoi(b bool) int {
	if b {
		return 1
	}

	return 0
}

// affectedDeadlines are the open deadlines whose window meets the changed days.
// The window is [trigger, fatal] for forward deadlines, [fatal, trigger] for one
// counted back from a hearing (#103, F4), and starts at the portal date when an
// alternate trigger is earlier (#103, F3).
func affectedDeadlines(ctx context.Context, previous *models.CalendarEntry, current models.CalendarEntry) ([]models.Deadline, error) {
	start, end := current.StartsOn, current.EndsOn
	if previous != nil {
		start, end = earlier(start, previous.StartsOn), later(end, previous.EndsOn)
	}
	q := model.Query[models.Deadline]().WhereNull("completed_at").WhereNull("cancelled_at").WhereRaw("trigger_date IS NOT NULL").
		WhereRaw(`((trigger_date <= ? AND fatal_deadline >= ?) OR (fatal_deadline <= ? AND trigger_date >= ?)
			OR (alternate_trigger_date <= ? AND fatal_deadline >= ?))`, end, start, end, start, end, start)
	if current.FirmID != nil {
		q = q.WhereEq("firm_id", *current.FirmID)
	}

	return q.OrderBy("id").Get(ctx)
}

func earlier(a, b date.Date) date.Date {
	if b.Before(a) {
		return b
	}

	return a
}

func later(a, b date.Date) date.Date {
	if b.After(a) {
		return b
	}

	return a
}

func entryCourt(ctx context.Context, e models.CalendarEntry) (*models.Court, error) {
	if e.CourtID == nil {
		return nil, nil
	}
	court, err := model.Query[models.Court]().WhereEq("id", *e.CourtID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &court, err
}

func scopeCanMatch(current models.CalendarEntry, previous *models.CalendarEntry, court *models.Court, ref courtref.Ref) bool {
	if matches(current, court, ref) {
		return true
	}

	return previous != nil && matches(*previous, court, ref)
}

func matches(e models.CalendarEntry, court *models.Court, ref courtref.Ref) bool {
	switch e.Scope {
	case models.ScopeNational:
		return true
	case models.ScopeSegment:
		return e.Segment != nil && ref.Segment != 0 && *e.Segment == int(ref.Segment)
	}

	return court != nil && int(ref.Segment) == court.Segment && int(ref.Tribunal) == court.TribunalCode
}

func propose(ctx context.Context, d *models.Deadline, entry models.CalendarEntry, actorID *int64) (bool, error) {
	req, ok := RequestFor(d)
	if !ok {
		return false, nil
	}
	calc, ok, err := tryCalculate(ctx, d.FirmID, req)
	if !ok || err != nil {
		return false, err
	}
	if err := SupersedePending(ctx, d.ID); err != nil || calc.FatalDate == d.FatalDeadline {
		return false, err
	}
	review := newReview(d, entry, calc)
	if err := model.Create(ctx, &review); err != nil {
		return false, err
	}
	err = logReview(ctx, d, review, entry, actorID)

	return err == nil, err
}

func logReview(ctx context.Context, d *models.Deadline, review models.DeadlineReview, entry models.CalendarEntry, actorID *int64) error {
	return logDeadline(ctx, d, actorID, "deadline.review_created", map[string]any{
		"review_id": review.ID, "calendar_entry_id": entry.ID, "entry_key": entry.EntryKey, "revision": entry.Revision,
		"previous_fatal_deadline": d.FatalDeadline, "proposed_fatal_deadline": review.ProposedFatalDeadline,
	})
}

func newReview(d *models.Deadline, entry models.CalendarEntry, calc deadlines.Calculation) models.DeadlineReview {
	return models.DeadlineReview{
		FirmID: d.FirmID, DeadlineID: d.ID, CalendarEntryID: &entry.ID, Status: models.ReviewPending,
		PreviousFatalDeadline: d.FatalDeadline, ProposedFatalDeadline: calc.FatalDate,
		PreviousSoftDeadline: d.SoftDeadline, ProposedSoftDeadline: calc.SoftDate,
		ProposedPublicationDate: calc.PublicationDate, Reason: reasonFor(entry),
		ProposedCalculation: db.JSON[deadlines.Calculation]{V: calc},
	}
}

// SupersedePending marks the deadline's pending proposals as superseded (also
// used when a #91 decision changes the deadline).
func SupersedePending(ctx context.Context, deadlineID int64) error {
	_, err := db.Exec(ctx, `UPDATE deadline_reviews SET status = ?, updated_at = ? WHERE deadline_id = ? AND status = ?`,
		models.ReviewSuperseded, time.Now().UTC(), deadlineID, models.ReviewPending)

	return err
}

func reasonFor(e models.CalendarEntry) string {
	change := "entrada revisada"
	switch {
	case e.Status == models.EntryRevoked:
		change = "entrada revogada"
	case e.Revision == 1:
		change = "nova entrada"
	}
	period := deadlines.FormatDateBR(e.StartsOn)
	if e.StartsOn != e.EndsOn {
		period += " a " + deadlines.FormatDateBR(e.EndsOn)
	}
	reason := fmt.Sprintf("Calendário forense: %s — %s (%s; %s)", change, e.Title, period, e.LegalBasis)
	if e.ChangeReason != nil {
		reason += ". Motivo: " + *e.ChangeReason
	}

	return string([]rune(reason)[:min(len([]rune(reason)), 1000)])
}
