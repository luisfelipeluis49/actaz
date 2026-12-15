// Package ratelimit implements a serialized token-bucket + exponential-backoff
// HTTP rate limiter shared across judicial API connectors (#82, #107).
package ratelimit

import (
	"context"
	"strconv"
	"strings"
	"sync"
	"time"
)

const (
	// Pause is the wait after a spent window or initial 429 response.
	Pause = 60 * time.Second
	// MaxPause caps exponential backoff.
	MaxPause = 16 * time.Minute
	// Burst is the token-bucket capacity (20 requests per minute).
	Burst = 20
	// Spacing is the refill interval per request.
	Spacing = 3 * time.Second
)

// Clock abstracts monotonic time and sleeping for deterministic unit tests.
type Clock interface {
	Now() time.Duration
	Sleep(ctx context.Context, d time.Duration) error
}

// SystemClock uses real wall/monotonic time.
type SystemClock struct{ origin time.Time }

// NewSystemClock starts a real clock at now.
func NewSystemClock() *SystemClock { return &SystemClock{origin: time.Now()} }

// Now returns duration since clock start.
func (c *SystemClock) Now() time.Duration { return time.Since(c.origin) }

// Sleep waits d or until ctx is cancelled.
func (c *SystemClock) Sleep(ctx context.Context, d time.Duration) error {
	timer := time.NewTimer(d)
	defer timer.Stop()
	select {
	case <-timer.C:
		return nil
	case <-ctx.Done():
		return ctx.Err()
	}
}

// Backoff computes wait duration after n consecutive 429s: Pause * 2^(n-1), capped.
func Backoff(consecutive429 int) time.Duration {
	exponent := min(max(consecutive429-1, 0), 16)

	return min(Pause*time.Duration(1<<exponent), MaxPause)
}

// RateLimiter serializes requests and enforces pauses/backoff across a connector.
type RateLimiter struct {
	clock          Clock
	mu             sync.Mutex
	blockedUntil   *time.Duration
	bucketAt       time.Duration
	consecutive429 int
}

// New builds a RateLimiter on clock.
func New(clock Clock) *RateLimiter { return &RateLimiter{clock: clock} }

// Permit represents one granted request slot.
type Permit struct{ limiter *RateLimiter }

// Acquire waits for any active backoff/pause and a bucket token.
func (l *RateLimiter) Acquire(ctx context.Context) (*Permit, error) {
	l.mu.Lock()
	if err := l.wait(ctx); err != nil {
		l.mu.Unlock()

		return nil, err
	}
	l.bucketAt = max(l.bucketAt, l.clock.Now()) + Spacing

	return &Permit{limiter: l}, nil
}

func (l *RateLimiter) wait(ctx context.Context) error {
	if now := l.clock.Now(); l.blockedUntil != nil && *l.blockedUntil > now {
		if err := l.clock.Sleep(ctx, *l.blockedUntil-now); err != nil {
			return err
		}
	}
	allowance := Spacing * (Burst - 1)
	if wait := l.bucketAt - l.clock.Now() - allowance; wait > 0 {
		return l.clock.Sleep(ctx, wait)
	}

	return nil
}

// Record notes the HTTP outcome and releases the limiter mutex.
func (p *Permit) Record(status int, remaining *int) {
	l := p.limiter
	now := l.clock.Now()
	if status == 429 {
		l.consecutive429++
		until := now + Backoff(l.consecutive429)
		l.blockedUntil = &until
	} else {
		l.consecutive429, l.blockedUntil = 0, nil
		if remaining != nil && *remaining == 0 {
			until := now + Pause
			l.blockedUntil = &until
		}
	}
	l.mu.Unlock()
}

// ParseRemaining reads x-ratelimit-remaining; invalid or empty returns nil.
func ParseRemaining(header string) *int {
	n, err := strconv.Atoi(strings.TrimSpace(header))
	if err != nil {
		return nil
	}

	return &n
}
