package processmonitoringapi

import (
	"context"
	"sync"
)

// FakeKey is the provider key stored by FakeSource.
const FakeKey = "fake"

// FakeSource is a deterministic, in-memory Source for tests.
type FakeSource struct {
	mu        sync.Mutex
	movements map[string][]RawMovement
	queries   []MovementQuery
	failure   *SourceError
}

// NewFakeSource creates an empty FakeSource.
func NewFakeSource() *FakeSource {
	return &FakeSource{movements: make(map[string][]RawMovement)}
}

// Key returns "fake".
func (*FakeSource) Key() string { return FakeKey }

// Add registers a movement for the 20-digit CNJ number.
func (f *FakeSource) Add(cnjDigits string, movement RawMovement) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.movements[cnjDigits] = append(f.movements[cnjDigits], movement)
}

// FailWith configures an error to return on subsequent Fetch calls (nil clears it).
func (f *FakeSource) FailWith(err *SourceError) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.failure = err
}

// Queries returns a copy of all MovementQuery values received so far.
func (f *FakeSource) Queries() []MovementQuery {
	f.mu.Lock()
	defer f.mu.Unlock()
	out := make([]MovementQuery, len(f.queries))
	copy(out, f.queries)

	return out
}

// Fetch records q and returns the configured error or movements for q.CNJDigits.
func (f *FakeSource) Fetch(_ context.Context, q MovementQuery) ([]RawMovement, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.queries = append(f.queries, q)
	if f.failure != nil {
		errCopy := *f.failure
		return nil, &errCopy
	}
	list := f.movements[q.CNJDigits]
	out := make([]RawMovement, len(list))
	copy(out, list)

	return out, nil
}
