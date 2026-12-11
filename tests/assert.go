package tests

import (
	"encoding/json"
	"html"
	"net/http"
	"regexp"
	"strings"
	"testing"

	"go.laravel.com/webtest"
)

// These helpers take a response and return it, so calls chain like the
// framework's own assertions. Failures are reported on the test with the
// response summary.

var (
	pageVersion = regexp.MustCompile(`"version":"([^"]*)"`)
	// pageScript and pageAttr are the two places a full page carries its page
	// object: the framework's script tag and the Inertia default attribute.
	pageScript = regexp.MustCompile(`(?s)<script data-page="app"[^>]*>(.*?)</script>`)
	pageAttr   = regexp.MustCompile(`data-page="(\{[^"]*)"`)
)

// AssertInertia checks the page component and that each prop path (dot
// notation, as in webtest) holds the wanted value: a subset of the props.
func AssertInertia(_ testing.TB, res *webtest.Response, component string, props map[string]any) *webtest.Response {
	res.AssertInertia(component)

	for path, want := range props {
		res.AssertProp(path, want)
	}

	return res
}

// AssertForbidden checks the 403 of a signed-in member who lacks the permission.
func AssertForbidden(_ testing.TB, res *webtest.Response) *webtest.Response {
	return res.AssertForbidden()
}

// AssertUnauthenticated checks what a guest gets, by the kind of request that
// was sent: 401 for a JSON client (Accept: application/json, no X-Inertia), a
// redirect to the login page for a browser or an Inertia visit.
func AssertUnauthenticated(_ testing.TB, res *webtest.Response) *webtest.Response {
	first := res
	if len(res.Redirects) > 0 {
		first = res.Redirects[0]
	}

	if wantsJSON(first) {
		first.AssertUnauthorized()

		return res
	}

	return res.AssertRedirect("/login")
}

// wantsJSON reports whether the request behind res asked for JSON, as an API
// client does, rather than for a page.
func wantsJSON(res *webtest.Response) bool {
	if res.Request == nil {
		return false
	}

	header := res.Request.Header

	return strings.Contains(header.Get("Accept"), "application/json") && header.Get("X-Inertia") == ""
}

// AssertNotFound checks the uniform 404: a record of another firm answers
// exactly like an ID that does not exist, so nothing reveals it is there.
func AssertNotFound(t testing.TB, foreign, missing *webtest.Response) *webtest.Response {
	foreign.AssertNotFound()
	missing.AssertNotFound()

	if foreign.Body != missing.Body {
		t.Helper()
		t.Errorf("a record of another firm answers %q, a missing one %q: the 404 must be uniform",
			excerpt(foreign.Body), excerpt(missing.Body))
	}

	return foreign
}

func excerpt(body string) string {
	if len(body) > 200 {
		return body[:200]
	}

	return body
}

// AssertValidation422 checks that a field failed validation in the shape of
// the request: a JSON client gets 422 {message, errors: {field: [..]}}; an
// Inertia visit gets the page back with props.errors = {field: "message"}.
func AssertValidation422(_ testing.TB, res *webtest.Response, field string) *webtest.Response {
	res.AssertInvalid(field)

	if res.Status == http.StatusUnprocessableEntity {
		return res.AssertJSONPathWhere("errors."+field, func(messages []string) bool { return len(messages) > 0 })
	}

	// Prop[string] fails the test when the error is an array, not one string.
	_ = res.Prop[string]("errors." + field)

	return res
}

// decode decodes what a response carries: the JSON body, the page object of
// an X-Inertia response, or the page object of a full page (the framework's
// script tag, or the data-page attribute). ok is false for anything else.
func decode(res *webtest.Response) (value any, ok bool) {
	raw := res.Body

	if match := pageScript.FindStringSubmatch(raw); match != nil {
		raw = match[1]
	} else if match := pageAttr.FindStringSubmatch(raw); match != nil {
		raw = html.UnescapeString(match[1])
	}

	return value, json.Unmarshal([]byte(raw), &value) == nil
}

// payload is the JSON body, or the props of an Inertia page.
func payload(res *webtest.Response) (value any, ok bool) {
	value, ok = decode(res)
	if page, isMap := value.(map[string]any); ok && isMap && page["component"] != nil && page["props"] != nil {
		return page["props"], true
	}

	return value, ok
}

// AssertNoLeak fails when any forbidden name appears as a key, or any
// forbidden text appears in a value, anywhere in the response: the JSON body,
// or all of an Inertia page object (props, flash, everything). Pass the key
// names ("password", "remember_token") and the secrets themselves (the hash,
// the token), because a secret may leak under a renamed key. Matching ignores
// case; a body that is not JSON is scanned as text, raw and HTML-unescaped.
func AssertNoLeak(t testing.TB, res *webtest.Response, forbidden ...string) *webtest.Response {
	for _, token := range forbidden {
		if found := leakOf(res, strings.ToLower(token)); token != "" && found != "" {
			t.Helper()
			t.Errorf("the response leaks %q %s", token, found)
		}
	}

	return res
}

func leakOf(res *webtest.Response, token string) string {
	value, ok := decode(res)
	if ok {
		return findToken(value, token, "")
	}

	raw := strings.ToLower(res.Body + " " + html.UnescapeString(res.Body))

	return where(strings.Contains(raw, token), "in the body")
}

func where(found bool, place string) string {
	if found {
		return place
	}

	return ""
}

func findToken(value any, token, path string) string {
	switch v := value.(type) {
	case map[string]any:
		return findInMap(v, token, path)
	case []any:
		return findInList(v, token, path+"[]")
	case string:
		return where(strings.Contains(strings.ToLower(v), token), "as a value at "+path)
	}

	return ""
}

func findInList(items []any, token, path string) string {
	for _, item := range items {
		if found := findToken(item, token, path); found != "" {
			return found
		}
	}

	return ""
}

func findInMap(values map[string]any, token, path string) string {
	for key, item := range values {
		if strings.EqualFold(key, token) {
			return "as the key " + path + "." + key
		}

		if found := findToken(item, token, path+"."+key); found != "" {
			return found
		}
	}

	return ""
}

// AssertEmptyArrayNotNull checks that each path (dot notation, relative to
// the JSON body or the Inertia props) holds an array, [] when empty, never
// null: the React pages call .map on it. A missing path fails too.
func AssertEmptyArrayNotNull(t testing.TB, res *webtest.Response, paths ...string) *webtest.Response {
	value, ok := payload(res)
	if !ok {
		t.Helper()
		t.Error("the response is neither a JSON body nor an Inertia page")

		return res
	}

	for _, path := range paths {
		if _, isArray := lookup(value, path).([]any); !isArray {
			t.Helper()
			t.Errorf("%s is not an array (null or missing): the pages call .map on it", path)
		}
	}

	return res
}

func lookup(value any, path string) any {
	for _, key := range strings.Split(path, ".") {
		values, ok := value.(map[string]any)
		if !ok {
			return nil
		}

		value = values[key]
	}

	return value
}
