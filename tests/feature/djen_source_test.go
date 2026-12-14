package feature_test

import (
	"context"
	"encoding/json"
	"errors"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/httpclienttest"

	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/tests"
)

const djenAPI = "comunicaapi.pje.jus.br/api/v1/comunicacao*"

// sleepClock advances instantly on Sleep and records how long was asked for.
type sleepClock struct {
	now    time.Duration
	sleeps []time.Duration
}

func (c *sleepClock) Now() time.Duration { return c.now }

func (c *sleepClock) Sleep(_ context.Context, d time.Duration) error {
	c.sleeps = append(c.sleeps, d)
	c.now += d

	return nil
}

// djenWorld fakes the API: no test reaches the live one.
type djenWorld struct {
	firm   *tests.Firm
	http   *httpclienttest.Fake
	clock  *sleepClock
	source *publications.DJEN
}

func newDJENWorld(t *testing.T) djenWorld {
	t.Helper()

	firm := tests.NewFirm(t)
	clock := &sleepClock{}
	limiter := publications.NewRateLimiter(clock)

	return djenWorld{
		firm: firm, clock: clock, http: httpclienttest.New(firm.Client).PreventStrayRequests(),
		source: publications.NewDJENWithLimiter(publications.DJENBaseURL, limiter),
	}
}

func djenPage(t *testing.T) json.RawMessage {
	t.Helper()

	body, err := os.ReadFile(filepath.Join("..", "fixtures", "djen", "comunicacao.json"))
	if err != nil {
		t.Fatal(err)
	}

	return body
}

func byOAB() publications.Query {
	return publications.Query{Number: "999001", State: "SP", From: date.Date{Year: 2026, Month: 11, Day: 26}, To: date.Date{Year: 2026, Month: 12, Day: 1}}
}

func (w djenWorld) fetch(q publications.Query) (publications.Fetched, error) {
	return w.source.Fetch(w.firm.Client.Context(), q)
}

func TestDJENQueriesByOABNumberAndStateWithPagesOf100(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	w.http.Respond(djenAPI, httpclienttest.JSON(djenPage(t)).WithHeader("x-ratelimit-remaining", "19"))

	fetched, err := w.fetch(byOAB())

	if err != nil || len(fetched.Items) != 3 || fetched.Requests != 1 || *fetched.HTTPStatus != 200 {
		t.Fatalf("fetched = %+v, %v", fetched, err)
	}
	w.http.AssertSentCount(1)
	w.http.AssertSent(func(r *httpclienttest.Request) bool {
		return strings.HasPrefix(r.URL, "https://comunicaapi.pje.jus.br/api/v1/comunicacao?") && containsAll(r.URL,
			"numeroOab=999001", "ufOab=SP", "itensPorPagina=100", "pagina=1", "dataDisponibilizacaoInicio=2026-11-26", "dataDisponibilizacaoFim=2026-12-01")
	})
	if len(w.clock.sleeps) != 0 {
		t.Errorf("slept %v", w.clock.sleeps)
	}
}

func containsAll(s string, parts ...string) bool {
	for _, p := range parts {
		if !strings.Contains(s, p) {
			return false
		}
	}

	return true
}

func TestDJENQueriesByCNJNumber(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	w.http.Respond(djenAPI, httpclienttest.JSON(djenPage(t)))

	q := publications.Query{Digits: "10001233520248260100", From: byOAB().From, To: byOAB().To}
	if _, err := w.fetch(q); err != nil {
		t.Fatal(err)
	}

	w.http.AssertSent(func(r *httpclienttest.Request) bool {
		return strings.Contains(r.URL, "numeroProcesso=10001233520248260100") && !strings.Contains(r.URL, "numeroOab")
	})
}

// manyItems is count items cloned from the fixture's first, with distinct ids.
func manyItems(t *testing.T, count, offset, total int) map[string]any {
	t.Helper()

	template := djenFixture(t, "comunicacao.json")[0]
	items := make([]any, count)
	for i := range items {
		item := maps.Clone(template)
		item["id"] = json.Number(strconv.Itoa(910000000 + offset + i))
		items[i] = item
	}

	return map[string]any{"status": "success", "count": total, "items": items}
}

func TestDJENFollowsPagesUntilCountIsReached(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	w.http.Respond(djenAPI, httpclienttest.AnswerFunc(func(r *httpclienttest.Request) httpclienttest.Answer {
		if strings.Contains(r.URL, "pagina=2") {
			return httpclienttest.JSON(manyItems(t, 50, 100, 150))
		}

		return httpclienttest.JSON(manyItems(t, 100, 0, 150))
	}))

	fetched, err := w.fetch(byOAB())

	if err != nil || len(fetched.Items) != 150 || fetched.Requests != 2 {
		t.Fatalf("fetched %d items in %d requests, %v", len(fetched.Items), fetched.Requests, err)
	}
	w.http.AssertNotSent(func(r *httpclienttest.Request) bool { return strings.Contains(r.URL, "pagina=3") })
}

func TestDJENWaitsSixtySecondsAfterA429AndRetries(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	w.http.Respond(djenAPI, httpclienttest.NewSequence(
		httpclienttest.Status(429), httpclienttest.JSON(djenPage(t)).WithHeader("x-ratelimit-remaining", "18")))

	fetched, err := w.fetch(byOAB())

	if err != nil || len(fetched.Items) != 3 || fetched.Requests != 2 {
		t.Fatalf("fetched = %+v, %v", fetched, err)
	}
	if !slices.Equal(w.clock.sleeps, []time.Duration{time.Minute}) {
		t.Errorf("sleeps = %v", w.clock.sleeps)
	}
}

func TestDJENPausesWhenTheWindowBudgetIsSpent(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	w.http.Respond(djenAPI, httpclienttest.JSON(djenPage(t)).WithHeader("x-ratelimit-remaining", "0"))

	if _, err := w.fetch(byOAB()); err != nil || len(w.clock.sleeps) != 0 {
		t.Fatalf("first: %v, slept %v", err, w.clock.sleeps)
	}
	if _, err := w.fetch(byOAB()); err != nil {
		t.Fatal(err)
	}

	if !slices.Equal(w.clock.sleeps, []time.Duration{time.Minute}) {
		t.Errorf("sleeps = %v", w.clock.sleeps)
	}
}

func TestDJENGivesUpAfterRepeated429s(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	w.http.Respond(djenAPI, httpclienttest.Status(429))

	_, err := w.fetch(byOAB())

	var failure *publications.SourceError
	if !errors.As(err, &failure) || failure.HTTPStatus == nil || *failure.HTTPStatus != 429 || len(w.clock.sleeps) != 2 {
		t.Fatalf("err = %v, sleeps = %v", err, w.clock.sleeps)
	}
}

func TestDJENErrorsNeverCarryTheURLOrTheBody(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	w.http.Respond(djenAPI, httpclienttest.Status(500).WithBody([]byte("Texto sigiloso da intimação de FULANO EXEMPLO")))

	_, err := w.fetch(byOAB())

	var failure *publications.SourceError
	if !errors.As(err, &failure) || *failure.HTTPStatus != 500 {
		t.Fatalf("err = %v", err)
	}
	for _, leak := range []string{"999001", "comunicaapi", "FULANO"} {
		if strings.Contains(err.Error(), leak) {
			t.Errorf("error %q leaks %q", err, leak)
		}
	}
	if !strings.Contains(err.Error(), "HTTP 500") {
		t.Errorf("error %q lacks the status", err)
	}
}

func TestDJENConnectionFailuresAreReportedWithoutDetails(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	w.http.Respond(djenAPI, httpclienttest.FailedConnection())

	_, err := w.fetch(byOAB())

	var failure *publications.SourceError
	if !errors.As(err, &failure) || failure.HTTPStatus != nil || err.Error() != "oab query failed: connection failed" {
		t.Fatalf("err = %v", err)
	}
}
