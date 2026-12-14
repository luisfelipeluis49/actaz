package publications_test

import (
	"context"
	"slices"
	"testing"
	"time"

	"github.com/luisfelipeluis49/actaz/support/publications"
)

// fakeClock advances time instantly on Sleep and records how long was asked for.
type fakeClock struct {
	now    time.Duration
	sleeps []time.Duration
}

func (c *fakeClock) Now() time.Duration { return c.now }

func (c *fakeClock) Sleep(_ context.Context, d time.Duration) error {
	c.sleeps = append(c.sleeps, d)
	c.now += d

	return nil
}

func answer(t *testing.T, l *publications.RateLimiter, status int, remaining *int) {
	t.Helper()
	permit, err := l.Acquire(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	permit.Record(status, remaining)
}

func ptr(n int) *int { return &n }

func newLimiter() (*fakeClock, *publications.RateLimiter) {
	clock := &fakeClock{}

	return clock, publications.NewRateLimiter(clock)
}

func TestRequestsWithBudgetLeftDoNotWait(t *testing.T) {
	t.Parallel()
	clock, l := newLimiter()

	answer(t, l, 200, ptr(19))
	answer(t, l, 200, ptr(18))
	answer(t, l, 200, nil)

	if len(clock.sleeps) != 0 {
		t.Fatalf("slept %v", clock.sleeps)
	}
}

func TestItWaitsSixtySecondsAfterA429AsTheDJENSpecAdvises(t *testing.T) {
	t.Parallel()
	clock, l := newLimiter()

	answer(t, l, 429, nil)
	answer(t, l, 200, ptr(19))

	if !slices.Equal(clock.sleeps, []time.Duration{time.Minute}) {
		t.Fatalf("sleeps = %v", clock.sleeps)
	}
}

func TestItWaitsWhenTheRemainingHeaderReachesZeroButOnlyForWhatIsLeft(t *testing.T) {
	t.Parallel()
	clock, l := newLimiter()

	answer(t, l, 200, ptr(0))
	clock.now += 45 * time.Second
	answer(t, l, 200, ptr(10))

	if !slices.Equal(clock.sleeps, []time.Duration{15 * time.Second}) {
		t.Fatalf("sleeps = %v", clock.sleeps)
	}
}

func TestAPauseThatAlreadyElapsedCostsNothing(t *testing.T) {
	t.Parallel()
	clock, l := newLimiter()

	answer(t, l, 200, ptr(0))
	clock.now += 61 * time.Second
	answer(t, l, 200, ptr(19))

	if len(clock.sleeps) != 0 {
		t.Fatalf("slept %v", clock.sleeps)
	}
}

func TestConsecutive429sBackOffExponentiallyAndSuccessResets(t *testing.T) {
	t.Parallel()
	clock, l := newLimiter()

	for _, status := range []int{429, 429, 429, 200, 429, 200} {
		answer(t, l, status, ptr(10))
	}

	want := []time.Duration{time.Minute, 2 * time.Minute, 4 * time.Minute, time.Minute}
	if !slices.Equal(clock.sleeps, want) {
		t.Fatalf("sleeps = %v, want %v", clock.sleeps, want)
	}
}

func TestTheBackoffStartsAtOneMinuteAndIsCapped(t *testing.T) {
	t.Parallel()

	for n, want := range map[int]time.Duration{1: time.Minute, 2: 2 * time.Minute, 5: 16 * time.Minute, 6: publications.MaxPause, 100: publications.MaxPause} {
		if got := publications.Backoff(n); got != want {
			t.Errorf("Backoff(%d) = %v, want %v", n, got, want)
		}
	}
}

func TestTheBucketSpacesRequestsWithoutARateHeader(t *testing.T) {
	t.Parallel()
	clock, l := newLimiter()

	for range publications.Burst {
		answer(t, l, 200, nil)
	}
	if len(clock.sleeps) != 0 {
		t.Fatalf("a full bucket must not wait, slept %v", clock.sleeps)
	}
	answer(t, l, 200, nil)
	clock.now += time.Minute
	for range publications.Burst - 1 {
		answer(t, l, 200, nil)
	}

	if !slices.Equal(clock.sleeps, []time.Duration{publications.Spacing}) {
		t.Fatalf("sleeps = %v", clock.sleeps)
	}
}

func TestTheRemainingHeaderIsParsedLeniently(t *testing.T) {
	t.Parallel()

	if got := publications.ParseRemaining(" 0 "); got == nil || *got != 0 {
		t.Errorf("ParseRemaining(' 0 ') = %v", got)
	}
	if publications.ParseRemaining("abc") != nil || publications.ParseRemaining("") != nil {
		t.Error("unreadable headers must be unknown")
	}
}
