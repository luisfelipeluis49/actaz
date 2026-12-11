package tests

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"go.laravel.com/httpclient"
)

// forgive removes the dials a test provoked on purpose, so the guard's own
// cleanup does not fail the test.
func forgive(start int) {
	refused.mu.Lock()
	defer refused.mu.Unlock()

	refused.dials = refused.dials[:start]
}

func TestTheApplicationHTTPClientRefusesTheNetwork(t *testing.T) {
	client := New(t)
	start := refused.count()

	_, err := httpclient.Get(client.Context(), "http://192.0.2.1/")

	if err == nil || !strings.Contains(err.Error(), "tests never reach the network") {
		t.Errorf("a dial to 192.0.2.1 was not refused: %v", err)
	}

	if len(refused.since(start)) != 1 {
		t.Errorf("the refused dial was not recorded: %v", refused.since(start))
	}

	forgive(start)
}

func TestRawNetHTTPCallersAreGuardedToo(t *testing.T) {
	start := refused.count()

	_, err := http.Get("http://192.0.2.1/") //nolint:noctx // the guard is the point

	if err == nil || refused.count() != start+1 {
		t.Errorf("http.DefaultTransport dialed out: %v", err)
	}

	forgive(start)
}

func TestLoopbackStaysOpenForHTTPTestServers(t *testing.T) {
	client := New(t)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte("ok"))
	}))
	defer server.Close()

	res, err := httpclient.Get(client.Context(), server.URL)
	if err != nil || res.Status != http.StatusOK {
		t.Fatalf("a loopback server was refused: %v", err)
	}
}
