// Package httperr builds the errors a service returns so a handler can pass
// them straight to web.Fail: a field validation error and a bare status.
package httperr

import (
	"net/http"

	"go.laravel.com/validation"
	"go.laravel.com/web"
)

// Field is a validation error on one field, shown as the Inertia error string
// or the JSON 422 body like any failed Validate.
func Field(field, message string) error {
	return &web.InputError{Fields: validation.Errors{{Field: field, Messages: []string{message}}}}
}

// NotFound is the uniform 404 of a missing or foreign record.
func NotFound() error { return &web.Error{Status: http.StatusNotFound} }

// Forbidden is a 403.
func Forbidden() error { return &web.Error{Status: http.StatusForbidden} }

// Conflict is a 409 for stale-revision optimistic locking failures.
func Conflict(message string) error { return &web.Error{Status: http.StatusConflict, Message: message} }
