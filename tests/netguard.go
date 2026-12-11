package tests

import (
	"context"
	"fmt"
	"net"
	"net/http"
	"sync"
	"syscall"
	"testing"
	"time"
)

// The network guard keeps the Rust rule "tests never reach the network".
// Two layers, both installed by New (never at import time):
//
//   - the application's own HTTP client, which the framework builds with a
//     dialer of its own, goes through a transport with a per-test log, so the
//     test that dialed is the one that fails;
//   - http.DefaultTransport, for raw net/http callers. It has no per-test
//     owner, so it refuses the dial and records it only when the request
//     context carries a log (withDialLog); other callers see the error only.
//
// A dial to anything but a loopback address or a unix socket is refused, and
// the owning test fails when it ends, even if the code under test swallowed
// the error. Not covered: raw net.Dial calls, SMTP and the AWS SDK transports.

// dialLog is the refused dials of one test.
type dialLog struct {
	mu    sync.Mutex
	dials []string
}

func (l *dialLog) add(address string) {
	if l == nil {
		return
	}

	l.mu.Lock()
	defer l.mu.Unlock()

	l.dials = append(l.dials, address)
}

func (l *dialLog) list() []string {
	l.mu.Lock()
	defer l.mu.Unlock()

	return append([]string(nil), l.dials...)
}

type dialLogKey struct{}

// withDialLog lets a request through http.DefaultTransport name its test.
func withDialLog(ctx context.Context, l *dialLog) context.Context {
	return context.WithValue(ctx, dialLogKey{}, l)
}

var installDefault sync.Once

// guardDefaultTransport replaces http.DefaultTransport once per test binary.
//
// WHY here and not in init(): importing package tests must not change a global
// of every program that links it, and the replacement belongs next to the
// other test setup that New does, where a reader looks for it. Once is enough
// because every test of the binary goes through New first.
func guardDefaultTransport() {
	installDefault.Do(func() { http.DefaultTransport = guardedTransport(nil) })
}

// local reports whether address (host:port) names this machine.
func local(address string) bool {
	host, _, err := net.SplitHostPort(address)
	if err != nil {
		host = address
	}

	if host == "localhost" {
		return true
	}

	ip := net.ParseIP(host)

	return ip != nil && ip.IsLoopback()
}

// guardDial refuses what is not local before any resolution or connection.
func guardDial(log *dialLog, network, address string) error {
	if network == "unix" || network == "unixgram" || local(address) {
		return nil
	}

	log.add(address)

	return fmt.Errorf("tests never reach the network: refused a dial to %s (see docs/migration/go-testing.md)", address)
}

// guardedTransport is an *http.Transport (the framework clones
// http.DefaultTransport as one) that only dials this machine. Refused dials
// go to log, or to the log of the request context when log is nil.
func guardedTransport(log *dialLog) *http.Transport {
	dialer := &net.Dialer{
		Timeout: 10 * time.Second,
		Control: func(network, address string, _ syscall.RawConn) error { return guardDial(nil, network, address) },
	}

	return &http.Transport{
		Proxy:           nil,
		DialContext:     guardedDial(dialer, log),
		MaxIdleConns:    10,
		IdleConnTimeout: 30 * time.Second,
	}
}

type dialFunc func(ctx context.Context, network, address string) (net.Conn, error)

func guardedDial(dialer *net.Dialer, log *dialLog) dialFunc {
	return func(ctx context.Context, network, address string) (net.Conn, error) {
		owner := log
		if owner == nil {
			owner, _ = ctx.Value(dialLogKey{}).(*dialLog)
		}

		if err := guardDial(owner, network, address); err != nil {
			return nil, err
		}

		return dialer.DialContext(ctx, network, address)
	}
}

// failOnStrayDials makes the test fail when anything of it dialed out.
func failOnStrayDials(t testing.TB, log *dialLog) {
	t.Cleanup(func() {
		if dials := log.list(); len(dials) > 0 {
			t.Errorf("the test reached for the network (tests must stay on localhost or httptest): %v", dials)
		}
	})
}
