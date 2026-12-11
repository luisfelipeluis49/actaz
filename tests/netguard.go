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
// Two layers: http.DefaultTransport is replaced for raw net/http callers
// (package init), and tests.New wraps the application's own HTTP client, which
// the framework builds with a dialer of its own. A dial to anything but a
// loopback address or a unix socket is refused, recorded, and reported as a
// test failure when the test ends, even if the code under test swallows the
// error. Not covered: raw net.Dial calls, SMTP and the AWS SDK transports.

type dialLog struct {
	mu    sync.Mutex
	dials []string
}

var refused dialLog

func (l *dialLog) add(address string) {
	l.mu.Lock()
	defer l.mu.Unlock()

	l.dials = append(l.dials, address)
}

func (l *dialLog) since(start int) []string {
	l.mu.Lock()
	defer l.mu.Unlock()

	return append([]string(nil), l.dials[start:]...)
}

func (l *dialLog) count() int {
	l.mu.Lock()
	defer l.mu.Unlock()

	return len(l.dials)
}

func init() {
	http.DefaultTransport = guardedTransport()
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
func guardDial(network, address string) error {
	if network == "unix" || network == "unixgram" || local(address) {
		return nil
	}

	refused.add(address)

	return fmt.Errorf("tests never reach the network: refused a dial to %s (see docs/migration/go-testing.md)", address)
}

// guardedTransport is an *http.Transport (the framework clones
// http.DefaultTransport as one) that only dials this machine.
func guardedTransport() *http.Transport {
	dialer := &net.Dialer{
		Timeout: 10 * time.Second,
		Control: func(network, address string, _ syscall.RawConn) error { return guardDial(network, address) },
	}

	return &http.Transport{
		Proxy: nil,
		DialContext: func(ctx context.Context, network, address string) (net.Conn, error) {
			if err := guardDial(network, address); err != nil {
				return nil, err
			}

			return dialer.DialContext(ctx, network, address)
		},
		MaxIdleConns:    10,
		IdleConnTimeout: 30 * time.Second,
	}
}

// failOnStrayDials makes the test fail when anything dialed out while it ran.
func failOnStrayDials(t testing.TB) {
	start := refused.count()

	t.Cleanup(func() {
		if dials := refused.since(start); len(dials) > 0 {
			t.Errorf("the test reached for the network (tests must stay on localhost or httptest): %v", dials)
		}
	})
}
