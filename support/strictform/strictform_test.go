package strictform_test

import (
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/support/strictform"
)

func request(contentType, body string) *web.Request {
	raw := httptest.NewRequest(http.MethodPatch, "/x", strings.NewReader(body))
	raw.Header.Set("Content-Type", contentType)

	return web.NewRequest(raw)
}

var cases = []struct {
	name, contentType, body string
	key                     string
	found                   bool
}{
	{"an extra key in JSON", "application/json", `{"a":1,"published":true}`, "published", true},
	{"an extra key in a urlencoded form", "application/x-www-form-urlencoded", "a=1&published=1", "published", true},
	{"declared keys only", "application/json", `{"a":1}`, "", false},
	{"the framework keys are ignored", "application/x-www-form-urlencoded", "a=1&_token=x&_method=PATCH", "", false},
	{"an empty body", "application/json", "", "", false},
	{"malformed JSON has no keys", "application/json", `{"a":`, "", false},
	{"a JSON array has no named keys", "application/json", `[{"published":true}]`, "", false},
	{"multipart is not inspected", "multipart/form-data; boundary=x", "--x\r\nContent-Disposition: form-data; name=\"published\"\r\n\r\n1\r\n--x--\r\n", "", false},
	{"the first extra key is the alphabetical one", "application/json", `{"z":1,"b":1,"a":1}`, "b", true},
}

func TestFirstUndeclaredKey(t *testing.T) {
	t.Parallel()

	for _, c := range cases {
		key, found, err := strictform.FirstUndeclaredKey(request(c.contentType, c.body), "a")
		if err != nil || key != c.key || found != c.found {
			t.Errorf("%s: got (%q, %v, %v), want (%q, %v)", c.name, key, found, err, c.key, c.found)
		}
	}
}

func TestTheBodyStaysReadable(t *testing.T) {
	t.Parallel()

	r := request("application/json", `{"a":1}`)
	if _, _, err := strictform.FirstUndeclaredKey(r, "a"); err != nil {
		t.Fatal(err)
	}

	if value, err := r.JSON[map[string]int](); err != nil || value["a"] != 1 {
		t.Fatalf("the handler could not read the body again: %v %v", value, err)
	}
}

func TestAnOversizedBodyIsRefusedBeforeItIsRead(t *testing.T) {
	t.Parallel()

	r := request("application/json", `{"a":"`+strings.Repeat("x", 100)+`"}`)
	r.SetLimits(web.Limits{Body: 50})

	_, _, err := strictform.FirstUndeclaredKey(r, "a")

	var refused *web.Error
	if !errorsAs(err, &refused) || refused.Status != http.StatusRequestEntityTooLarge {
		t.Fatalf("err = %v, want a 413", err)
	}
}

func errorsAs(err error, target **web.Error) bool { return errors.As(err, target) }
