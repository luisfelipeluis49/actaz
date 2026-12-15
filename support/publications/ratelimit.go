package publications

import (
	"sync"
	"time"

	"github.com/luisfelipeluis49/actaz/support/ratelimit"
)

// Re-export shared rate-limiter types and constants for DJEN callers and tests.
const (
	Pause    = ratelimit.Pause
	MaxPause = ratelimit.MaxPause
	Burst    = ratelimit.Burst
	Spacing  = ratelimit.Spacing
)

type (
	Clock       = ratelimit.Clock
	SystemClock = ratelimit.SystemClock
	RateLimiter = ratelimit.RateLimiter
	Permit      = ratelimit.Permit
)

// NewSystemClock starts a real clock at now.
func NewSystemClock() *SystemClock { return ratelimit.NewSystemClock() }

// Backoff is the wait after consecutive 429 responses.
func Backoff(consecutive429 int) time.Duration { return ratelimit.Backoff(consecutive429) }

// NewRateLimiter builds a limiter on a clock.
func NewRateLimiter(clock Clock) *RateLimiter { return ratelimit.New(clock) }

// ParseRemaining parses x-ratelimit-remaining.
func ParseRemaining(header string) *int { return ratelimit.ParseRemaining(header) }

var (
	djenLimiter     *RateLimiter
	djenLimiterOnce sync.Once
)

// DJENLimiter is the process-wide limiter; production code must always use it.
func DJENLimiter() *RateLimiter {
	djenLimiterOnce.Do(func() { djenLimiter = NewRateLimiter(NewSystemClock()) })

	return djenLimiter
}
