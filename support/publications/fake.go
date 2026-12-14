package publications

import (
	"context"
	"sync"
)

// FakeKey is the fake source's key.
const FakeKey = "fake"

// Fake is an in-memory source for tests and local development: DJEN-shaped
// items, filtered like the real API would.
type Fake struct {
	mu      sync.Mutex
	items   []map[string]any
	queries []Query
	failing bool
}

// NewFake holds the DJEN-shaped items.
func NewFake(items []map[string]any) *Fake { return &Fake{items: items} }

// Key is the source key.
func (f *Fake) Key() string { return FakeKey }

// SetItems replaces the items (to simulate an edit or a cancellation).
func (f *Fake) SetItems(items []map[string]any) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.items = items
}

// Fail makes every following query fail with HTTP 503.
func (f *Fake) Fail() {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.failing = true
}

// Queries are the queries received, in order.
func (f *Fake) Queries() []Query {
	f.mu.Lock()
	defer f.mu.Unlock()

	return append([]Query(nil), f.queries...)
}

// Fetch answers like the DJEN API would.
func (f *Fake) Fetch(_ context.Context, q Query) (Fetched, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.queries = append(f.queries, q)
	if f.failing {
		status := 503

		return Fetched{}, &SourceError{QueryKind: q.Kind(), HTTPStatus: &status, Reason: "unexpected status"}
	}
	status := 200
	fetched := Fetched{HTTPStatus: &status, Requests: 1}
	for _, item := range f.items {
		if raw, ok := ParseItem(item); ok && answers(q, raw) {
			fetched.Items = append(fetched.Items, raw)
		}
	}

	return fetched, nil
}

func answers(q Query, item Raw) bool {
	if item.AvailabilityDate.Before(q.From) || item.AvailabilityDate.After(q.To) {
		return false
	}
	if q.Digits != "" {
		return item.CaseDigits() == q.Digits
	}
	for _, l := range item.Lawyers {
		if l.Number == q.Number && l.State == q.State {
			return true
		}
	}

	return false
}
