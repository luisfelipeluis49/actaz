package processmonitoringapi

import (
	"context"
	"sync"
	"time"

	"github.com/luisfelipeluis49/actaz/support/ratelimit"
)

const (
	// Spacing is the minimum interval between two provider fetches (~85 fetches/min).
	Spacing = 700 * time.Millisecond
	// PauseAfter429 is how long all fetches pause after an HTTP 429.
	PauseAfter429 = 60 * time.Second
)

// ProviderLimiter spaces provider fetches and enforces pauses after HTTP 429.
type ProviderLimiter struct {
	clock   ratelimit.Clock
	spacing time.Duration
	mu      sync.Mutex
	nextAt  time.Duration
}

// NewProviderLimiter creates a ProviderLimiter backed by clock.
func NewProviderLimiter(clock ratelimit.Clock, spacing time.Duration) *ProviderLimiter {
	return &ProviderLimiter{clock: clock, spacing: spacing}
}

// Acquire waits until the next fetch slot is available, then reserves it.
func (l *ProviderLimiter) Acquire(ctx context.Context) error {
	l.mu.Lock()
	defer l.mu.Unlock()
	now := l.clock.Now()
	if l.nextAt > now {
		if err := l.clock.Sleep(ctx, l.nextAt-now); err != nil {
			return err
		}
	}
	l.nextAt = l.clock.Now() + l.spacing

	return nil
}

// Pause blocks fetches for PauseAfter429 after a 429 response.
func (l *ProviderLimiter) Pause() {
	l.mu.Lock()
	defer l.mu.Unlock()
	until := l.clock.Now() + PauseAfter429
	if until > l.nextAt {
		l.nextAt = until
	}
}

var (
	sharedOnce    sync.Once
	sharedLimiter *ProviderLimiter
)

// SharedLimiter returns the process-wide ProviderLimiter.
func SharedLimiter() *ProviderLimiter {
	sharedOnce.Do(func() {
		sharedLimiter = NewProviderLimiter(ratelimit.NewSystemClock(), Spacing)
	})

	return sharedLimiter
}
