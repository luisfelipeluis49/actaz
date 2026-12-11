// Package strictform rejects request keys a form did not declare, the Go form
// of serde's deny_unknown_fields: a client cannot slip an extra field (such as
// `published`) past a handler that names its inputs.
package strictform

import (
	"bytes"
	"encoding/json"
	"io"
	"maps"
	"net/url"
	"slices"

	"go.laravel.com/web"
)

// ignored are the framework's own keys, never part of a form's contract.
var ignored = []string{"_token", "_method"}

// Unknown returns the first body key that is not in allowed, or "". It reads
// JSON and URL-encoded bodies; the framework keeps the body bytes in place.
func Unknown(r *web.Request, allowed ...string) string {
	if r.Body == nil {
		return ""
	}

	raw, err := io.ReadAll(r.Body)
	r.Body = io.NopCloser(bytes.NewReader(raw))

	if err != nil || len(raw) == 0 {
		return ""
	}

	for _, key := range keys(r, raw) {
		if !slices.Contains(allowed, key) && !slices.Contains(ignored, key) {
			return key
		}
	}

	return ""
}

func keys(r *web.Request, raw []byte) []string {
	if r.IsJSON() {
		var object map[string]json.RawMessage
		_ = json.Unmarshal(raw, &object) // a malformed body has no keys; validation answers it

		return slices.Collect(maps.Keys(object))
	}

	values, err := url.ParseQuery(string(raw))
	if err != nil {
		return nil
	}

	return slices.Collect(maps.Keys(values))
}
