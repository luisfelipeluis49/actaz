package tests

import (
	"testing"
	"time"
	_ "time/tzdata" // LoadLocation must work on machines without zoneinfo (CI images)

	"go.laravel.com/laraveltest"
)

// SaoPaulo is the firm time zone (AGENTS.md section 1). The deadline and
// finance modules reason in it.
var SaoPaulo = mustLocation("America/Sao_Paulo")

func mustLocation(name string) *time.Location {
	zone, err := time.LoadLocation(name)
	if err != nil {
		panic(err)
	}

	return zone
}

// At parses "2006-01-02" or "2006-01-02 15:04" as a São Paulo wall-clock time.
func At(t testing.TB, value string) time.Time {
	t.Helper()

	for _, layout := range []string{"2006-01-02 15:04", "2006-01-02"} {
		if at, err := time.ParseInLocation(layout, value, SaoPaulo); err == nil {
			return at
		}
	}

	t.Fatalf("tests.At: %q is neither 2006-01-02 nor 2006-01-02 15:04", value)

	return time.Time{}
}

// FreezeAt stops the application's clock at a São Paulo wall-clock time.
// date.Now returns the machine's local zone whatever zone the instant was
// given in, so compare instants (Equal) or convert with Today and InSaoPaulo.
func FreezeAt(t testing.TB, client *laraveltest.Client, value string) *laraveltest.Client {
	t.Helper()

	return client.TravelTo(At(t, value))
}

// InSaoPaulo converts an instant to the firm time zone.
func InSaoPaulo(at time.Time) time.Time { return at.In(SaoPaulo) }

// Today is the application's current date in São Paulo, at midnight.
func Today(client *laraveltest.Client) time.Time {
	now := InSaoPaulo(client.Now())

	return time.Date(now.Year(), now.Month(), now.Day(), 0, 0, 0, 0, SaoPaulo)
}
