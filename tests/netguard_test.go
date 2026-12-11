package tests

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"go.laravel.com/httpclient"
)

func TestTheApplicationHTTPClientRefusesTheNetwork(t *testing.T) {
	client, log := newClient(t, nil)

	_, err := httpclient.Get(client.Context(), "http://192.0.2.1/")

	if err == nil || !strings.Contains(err.Error(), "tests never reach the network") {
		t.Errorf("a dial to 192.0.2.1 was not refused: %v", err)
	}

	if got := log.list(); len(got) != 1 {
		t.Errorf("the refused dial was not recorded on this test's log: %v", got)
	}

	log.dials = nil // provoked on purpose: the cleanup must not fail this test
}

func TestEachTestOwnsItsStrayDials(t *testing.T) {
	_, mine := newClient(t, nil)
	_, other := newClient(t, nil)

	if err := guardDial(other, "tcp", "192.0.2.1:80"); err == nil {
		t.Fatal("a stray dial was allowed")
	}

	if len(mine.list()) != 0 || len(other.list()) != 1 {
		t.Errorf("a dial landed on the wrong test: mine %v, other %v", mine.list(), other.list())
	}

	other.dials = nil
}

func TestRawNetHTTPCallersAreRefusedAndAttributedByContext(t *testing.T) {
	guardDefaultTransport()

	log := &dialLog{}
	request, _ := http.NewRequestWithContext(withDialLog(t.Context(), log), http.MethodGet, "http://192.0.2.1/", nil)

	if _, err := http.DefaultClient.Do(request); err == nil || len(log.list()) != 1 {
		t.Errorf("http.DefaultTransport dialed out: %v, %v", err, log.list())
	}
}

func TestLoopbackStaysOpenForHTTPTestServers(t *testing.T) {
	client, _ := newClient(t, nil)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte("ok"))
	}))
	defer server.Close()

	res, err := httpclient.Get(client.Context(), server.URL)
	if err != nil || res.Status != http.StatusOK {
		t.Fatalf("a loopback server was refused: %v", err)
	}
}
