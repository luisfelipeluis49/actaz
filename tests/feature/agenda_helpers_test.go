package feature_test

import (
	"testing"

	"go.laravel.com/date"
	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"
)

// The permission sets the Rust tests build members from. They are functions so
// no test can change another's set (a package slice is shared and mutable).
func agendaViewerKeys() []string  { return []string{"agenda.view", "law.cases.view"} }
func agendaNoCasesKeys() []string { return []string{"agenda.view", "agenda.manage"} }

func agendaDay(t testing.TB, text string) date.Date {
	t.Helper()

	parsed, err := date.Parse(text)
	if err != nil {
		t.Fatal(err)
	}

	return parsed
}

func agendaDayPtr(t testing.TB, text string) *date.Date {
	t.Helper()

	parsed := agendaDay(t, text)

	return &parsed
}

// agendaProp reads one Inertia prop of a page as a list of objects.
func agendaProp(t testing.TB, res *webtest.Response, path string) []map[string]any {
	t.Helper()

	var found []map[string]any
	res.AssertInertiaMatches(func(props *webtest.JSON) {
		props.Where(path, func(list []map[string]any) bool {
			found = list

			return true
		})
	})

	return found
}

// agendaIDs lists the numeric IDs of the objects of one kind ("" for every kind).
func agendaIDs(items []map[string]any, kind string) []int64 {
	ids := []int64{}
	for _, item := range items {
		if kind != "" && item["kind"] != kind {
			continue
		}
		if id, ok := item["id"].(float64); ok {
			ids = append(ids, int64(id))
		}
	}

	return ids
}

func agendaTaskIDs(t testing.TB, client *laraveltest.Client, url string) []int64 {
	t.Helper()

	return agendaIDs(agendaProp(t, client.Get(url), "tasks"), "")
}
