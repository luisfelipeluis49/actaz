package crmcapture

import (
	"go.laravel.com/crypt"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

func httperrNotFound() error { return httperr.NotFound() }

func httperrForbidden() error { return httperr.Forbidden() }

func ptr[T any](v T) *T { return &v }

// optional is nil for an empty string, so an unset column stays NULL.
func optional(text string) *string {
	if text == "" {
		return nil
	}

	return &text
}

// sealedText wraps text for an encrypted column; empty stays NULL.
func sealedText(text string) *crypt.Encrypted[string] {
	if text == "" {
		return nil
	}

	value := crypt.NewEncrypted(text)

	return &value
}
