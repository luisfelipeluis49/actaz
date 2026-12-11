// Package loginlock throttles failed logins, the Go form of the Rust
// security_hardening lockout. A pair (email, client IP) locks for 15 minutes
// after five failures; many failures for one email across all addresses only
// slow the login down, so a stranger cannot lock the account owner out.
package loginlock

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"strings"
	"time"
)

const (
	// MaxFailures is how many failed logins lock an (email, IP) pair.
	MaxFailures = 5
	// Window is how long a lock and the slowdown counter last.
	Window = 15 * time.Minute
	// SlowdownThreshold is the failures across all IPs before logins are slowed.
	SlowdownThreshold = 20
	// SlowdownDelay is how long a slowed login waits.
	SlowdownDelay = 2 * time.Second
)

// Message is shown for a locked pair, in pt-BR as the Rust app does.
const Message = "Muitas tentativas de login sem sucesso. Sua conta foi temporariamente bloqueada por 15 minutos."

// Sleeper waits d, or until ctx ends. Slowdown takes one so tests need not wait.
type Sleeper func(ctx context.Context, d time.Duration)

func sum(text string) string {
	digest := sha256.Sum256([]byte(text))

	return hex.EncodeToString(digest[:])
}

func normalize(email string) string { return strings.ToLower(strings.TrimSpace(email)) }

// pairKey identifies one (email, IP) pair; the hard lock applies to it only.
func pairKey(email, ip string) string { return sum(normalize(email) + "|" + strings.TrimSpace(ip)) }

// globalKey identifies an email across all IPs; it only slows logins down.
func globalKey(email string) string { return sum("global|" + normalize(email)) }

// Wait is the Sleeper the login uses: a timer that stops when ctx ends.
func Wait(ctx context.Context, d time.Duration) {
	timer := time.NewTimer(d)
	defer timer.Stop()

	select {
	case <-timer.C:
	case <-ctx.Done():
	}
}
