// Package strictform rejects request keys a form did not declare, the Go form
// of serde's deny_unknown_fields: a client cannot slip an extra field (such as
// `published`) past a handler that names its inputs.
package strictform

import (
	"bytes"
	"encoding/json"
	"io"
	"maps"
	"mime"
	"net/http"
	"net/url"
	"slices"

	"go.laravel.com/web"
)

// ignored are the framework's own keys, never part of a form's contract.
var ignored = []string{"_token", "_method"}

// FirstUndeclaredKey returns the first top-level body key that is not in
// allowed, and whether there was one. Keys are checked in alphabetical order,
// so the answer does not depend on map iteration.
//
// It reads JSON objects and URL-encoded forms. It finds nothing in an empty
// body, in malformed JSON (the form validation answers that with its own
// error), in a JSON array or scalar (no named keys), or in a multipart body:
// multipart carries files, whose route declares its own limits, and its text
// fields are the form struct's to validate. The body is read up to the
// request's Limits().Body; a larger one is a 413 error, never read whole.
// r.Body stays readable for the handler.
func FirstUndeclaredKey(r *web.Request, allowed ...string) (string, bool, error) {
	raw, err := readBounded(r)
	if err != nil || len(raw) == 0 {
		return "", false, err
	}

	for _, key := range sortedKeys(r, raw) {
		if !slices.Contains(allowed, key) && !slices.Contains(ignored, key) {
			return key, true, nil
		}
	}

	return "", false, nil
}

// Reject answers the request when its body holds a key outside allowed (422
// naming the key) or cannot be read (its own status); nil lets it through.
func Reject(r *web.Request, allowed ...string) *web.Response {
	key, found, err := FirstUndeclaredKey(r, allowed...)
	if err != nil {
		return web.Fail(err)
	}

	if found {
		return web.Invalid(key, "Campo desconhecido.")
	}

	return nil
}

// readBounded reads at most the body limit plus one byte, so an oversized body
// is refused before it is held in memory, and puts the bytes back. A negative
// limit (web.NoLimit) reads everything.
func readBounded(r *web.Request) ([]byte, error) {
	if r.Body == nil || r.Body == http.NoBody {
		return nil, nil
	}

	limit := r.Limits().Body

	raw, err := io.ReadAll(bounded(r.Body, limit))
	if err != nil {
		return nil, err
	}

	if limit >= 0 && int64(len(raw)) > limit {
		return nil, &web.Error{Status: http.StatusRequestEntityTooLarge, Message: "The request body is too large."}
	}

	r.Body = io.NopCloser(bytes.NewReader(raw))

	return raw, nil
}

func bounded(body io.Reader, limit int64) io.Reader {
	if limit < 0 {
		return body
	}

	return io.LimitReader(body, limit+1)
}

func sortedKeys(r *web.Request, raw []byte) []string {
	mediaType, _, _ := mime.ParseMediaType(r.Header.Get("Content-Type"))

	switch {
	case r.IsJSON():
		var object map[string]json.RawMessage
		_ = json.Unmarshal(raw, &object) // malformed or not an object: no keys

		return slices.Sorted(maps.Keys(object))
	case mediaType == "application/x-www-form-urlencoded":
		values, _ := url.ParseQuery(string(raw))

		return slices.Sorted(maps.Keys(values))
	}

	return nil
}
