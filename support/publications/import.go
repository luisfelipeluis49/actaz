package publications

import (
	"context"
	"time"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// Summary totals one import run.
type Summary struct {
	Queries, FailedQueries                                  int
	ItemsSeen, ItemsKept, ItemsNew, ItemsChanged, ItemsGone int
}

func (s *Summary) add(c counts) {
	s.ItemsSeen += c.seen
	s.ItemsKept += c.kept
	s.ItemsNew += c.added
	s.ItemsChanged += c.changed
	s.ItemsGone += c.cancelled
}

func (s *Summary) merge(o Summary) {
	s.Queries += o.Queries
	s.FailedQueries += o.FailedQueries
	s.ItemsSeen += o.ItemsSeen
	s.ItemsKept += o.ItemsKept
	s.ItemsNew += o.ItemsNew
	s.ItemsChanged += o.ItemsChanged
	s.ItemsGone += o.ItemsGone
}

// ImportAllFirms imports for every firm, one firm at a time.
func ImportAllFirms(ctx context.Context, source Source, plan Plan) (Summary, error) {
	firms, err := model.Query[models.Firm]().OrderBy("id").Get(ctx)
	if err != nil {
		return Summary{}, err
	}
	var total Summary
	for _, firm := range firms {
		s, err := ImportForFirm(ctx, source, firm.ID, plan)
		if err != nil {
			return total, err
		}
		total.merge(s)
	}

	return total, nil
}

// ImportForFirm runs the firm's queries and stores what matches. A failed query
// is audited and does not stop the others.
func ImportForFirm(ctx context.Context, source Source, firmID int64, plan Plan) (Summary, error) {
	m, err := loadMatcher(ctx, firmID)
	if err != nil {
		return Summary{}, err
	}
	var summary Summary
	for _, q := range m.queries(plan) {
		if err := importQuery(ctx, source, firmID, m, q, &summary); err != nil {
			return summary, err
		}
	}

	return summary, nil
}

// importQuery runs one query, stores what matches and writes its audit row.
func importQuery(ctx context.Context, source Source, firmID int64, m *matcher, q Query, summary *Summary) error {
	summary.Queries++
	started := time.Now().UTC()
	c, run, failed, err := runQuery(ctx, source, firmID, m, q)
	if err != nil {
		return err
	}
	if failed {
		summary.FailedQueries++
	}
	summary.add(c)
	run.StartedAt = started

	return auditRun(ctx, source.Key(), firmID, q, run, c)
}

// ImportItems stores items found outside the targeted queries (the caderno
// reconciliation, #89) through the same matching, sealing and storage. Call it
// only with items the firm has not stored yet. Returns how many were stored.
func ImportItems(ctx context.Context, sourceKey string, firmID int64, items []Raw) (int, error) {
	m, err := loadMatcher(ctx, firmID)
	if err != nil {
		return 0, err
	}
	var c counts
	for _, item := range items {
		if err := store(ctx, sourceKey, firmID, m, item, &c); err != nil {
			return c.added, err
		}
	}

	return c.added, nil
}

// fetchRun is what the audit row needs besides the counts.
type fetchRun struct {
	httpStatus *int
	requests   int
	errText    *string
	StartedAt  time.Time
}

func runQuery(ctx context.Context, source Source, firmID int64, m *matcher, q Query) (counts, fetchRun, bool, error) {
	var c counts
	fetched, err := source.Fetch(ctx, q)
	if err != nil {
		return c, failedRun(err), true, nil
	}
	for _, item := range fetched.Items {
		c.seen++
		if err := store(ctx, source.Key(), firmID, m, item, &c); err != nil {
			return c, fetchRun{}, false, err
		}
	}

	return c, fetchRun{httpStatus: fetched.HTTPStatus, requests: fetched.Requests}, false, nil
}

func failedRun(err error) fetchRun {
	text := err.Error()
	run := fetchRun{errText: &text}
	if se, ok := err.(*SourceError); ok { //nolint:errorlint // a source returns its own error value
		run.httpStatus = se.HTTPStatus
	}

	return run
}

func auditRun(ctx context.Context, source string, firmID int64, q Query, run fetchRun, c counts) error {
	finished := time.Now().UTC()
	row := models.PublicationImportRun{
		FirmID: firmID, Source: source, QueryKind: q.Kind(), QueryKey: q.RedactedKey(), DateFrom: q.From, DateTo: q.To,
		StartedAt: run.StartedAt, FinishedAt: &finished, HTTPStatus: run.httpStatus, Requests: run.requests,
		ItemsSeen: c.seen, ItemsKept: c.kept, ItemsNew: c.added, ItemsChanged: c.changed, ItemsCancel: c.cancelled, Error: run.errText,
	}

	return model.Create(ctx, &row)
}
