// Package webhooks serves unauthenticated external provider callbacks.
package webhooks

import (
	"encoding/json"
	"io"
	"log/slog"
	"net/http"

	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/signing"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// RedactedTarget returns path?[redacted] when query is non-empty so callback secrets never reach logs.
func RedactedTarget(path, query string) string {
	if query != "" {
		return path + "?[redacted]"
	}

	return path
}

// ZapSign serves POST /webhooks/assinaturas/zapsign.
func ZapSign(r *web.Request) *web.Response {
	secret := r.URL.Query().Get("secret")
	token, ok := parseZapSignToken(r)
	if !ok || secret == "" {
		return web.Abort(http.StatusNotFound)
	}
	signer := services.From(r).Signer
	if signer == nil {
		return web.Abort(http.StatusNotFound)
	}
	if err := signing.HandleCallback(r, token, secret, signer); err != nil {
		slog.WarnContext(r, "signature callback rejected",
			"target_uri", RedactedTarget(r.URL.Path, r.URL.RawQuery))
		return web.Fail(httperr.NotFound())
	}

	return web.JSON(map[string]bool{"received": true})
}

func parseZapSignToken(r *web.Request) (string, bool) {
	var body struct {
		Token string `json:"token"`
	}
	err := json.NewDecoder(io.LimitReader(r.Body, 256*1024)).Decode(&body)
	if err != nil || body.Token == "" || len(body.Token) > 160 {
		return "", false
	}

	return body.Token, true
}
