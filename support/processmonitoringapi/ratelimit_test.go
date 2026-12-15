package processmonitoringapi_test

import (
	"context"
	"sync"
	"testing"
	"time"

	"github.com/luisfelipeluis49/actaz/support/processmonitoringapi"
)

type fakeClock struct {
	mu     sync.Mutex
	now    time.Duration
	sleeps []time.Duration
}

func (c *fakeClock) Now() time.Duration {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.now
}

func (c *fakeClock) Sleep(_ context.Context, d time.Duration) error {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.sleeps = append(c.sleeps, d)
	c.now += d
	return nil
}

func TestSpacesFetchesAndPausesAfter429(t *testing.T) {
	clock := &fakeClock{}
	limiter := processmonitoringapi.NewProviderLimiter(clock, processmonitoringapi.Spacing)
	ctx := context.Background()

	mustAcquire(t, limiter, ctx)
	if len(clock.sleeps) != 0 {
		t.Fatalf("first fetch should not sleep, got %v", clock.sleeps)
	}
	mustAcquire(t, limiter, ctx)
	if len(clock.sleeps) != 1 || clock.sleeps[0] != processmonitoringapi.Spacing {
		t.Fatalf("second fetch sleep = %v, want [%v]", clock.sleeps, processmonitoringapi.Spacing)
	}
	limiter.Pause()
	mustAcquire(t, limiter, ctx)
	if last := clock.sleeps[len(clock.sleeps)-1]; last != processmonitoringapi.PauseAfter429 {
		t.Fatalf("post-429 sleep = %v, want %v", last, processmonitoringapi.PauseAfter429)
	}
}

func mustAcquire(t *testing.T, limiter *processmonitoringapi.ProviderLimiter, ctx context.Context) {
	t.Helper()
	if err := limiter.Acquire(ctx); err != nil {
		t.Fatal(err)
	}
}
