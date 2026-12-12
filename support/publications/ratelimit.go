package publications

import (
	"context"
	"strconv"
	"strings"
	"sync"
	"time"
)

// One process-wide limiter for DJEN requests (ADR 0013; spike 0007; #107).
//
// DJEN's OpenAPI spec (v1.0.4): requests are rate limited per IP, a 429 means
// "wait 1 minute", and several IPs to get around it is abuse. So every request
// goes through one serialised limiter, one at a time, from one egress IP:
//   - a token bucket of Burst requests refilled one per Spacing (20 a minute),
//     so it stays under the limit even when DJEN sends no remaining header;
//   - a Pause once x-ratelimit-remaining reaches zero;
//   - exponential backoff after consecutive 429s: Pause, then twice that, up to
//     MaxPause. Any other answer resets the backoff.
const (
	Pause    = 60 * time.Second
	MaxPause = 16 * time.Minute
	Burst    = 20
	Spacing  = 3 * time.Second
)

// Clock is monotonic time and sleeping, injectable so tests never wait.
type Clock interface {
	// Now is the time elapsed since an arbitrary, fixed origin.
	Now() time.Duration
	Sleep(ctx context.Context, d time.Duration) error
}

// SystemClock is the real clock.
type SystemClock struct{ origin time.Time }

// NewSystemClock starts a real clock at now.
func NewSystemClock() *SystemClock { return &SystemClock{origin: time.Now()} }

// Now is the time since the clock started.
func (c *SystemClock) Now() time.Duration { return time.Since(c.origin) }

// Sleep waits d, or until the context ends.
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

// Backoff is the wait after the nth 429 in a row: Pause · 2^(n-1), capped.
func Backoff(consecutive429 int) time.Duration {
	exponent := min(max(consecutive429-1, 0), 16)

	return min(Pause*time.Duration(1<<exponent), MaxPause)
}

// RateLimiter serialises requests and enforces the waits. Hold the Permit for
// the whole request and Record the answer.
type RateLimiter struct {
	clock Clock
	mu    sync.Mutex
	// blockedUntil: no request may start before it (a 429 or a spent window).
	blockedUntil *time.Duration
	// bucketAt is the bucket as a theoretical arrival time: full whenever it is
	// not after now; each request moves it Spacing later.
	bucketAt       time.Duration
	consecutive429 int
}

// NewRateLimiter builds a limiter on a clock.
func NewRateLimiter(clock Clock) *RateLimiter { return &RateLimiter{clock: clock} }

var (
	djenLimiter     *RateLimiter
	djenLimiterOnce sync.Once
)

// DJENLimiter is the process-wide limiter; production code must always use it.
func DJENLimiter() *RateLimiter {
	djenLimiterOnce.Do(func() { djenLimiter = NewRateLimiter(NewSystemClock()) })

	return djenLimiter
}

// Permit is one granted request.
type Permit struct{ limiter *RateLimiter }

// Acquire waits for the previous request, any pause and a token, then grants the
// next request.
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

// Record notes the answer this permit's request received and releases the
// limiter. remaining is nil when the header was absent or unreadable.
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

// ParseRemaining reads x-ratelimit-remaining; anything unreadable is unknown.
func ParseRemaining(header string) *int {
	n, err := strconv.Atoi(strings.TrimSpace(header))
	if err != nil {
		return nil
	}

	return &n
}
