package credentials

import (
	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
)

// RevealMeta is what a reveal logs: the case link only, never a value.
type RevealMeta = CreatedMeta

// Revealed is the only place a credential's login and password leave the
// server. It is JSON with `Cache-Control: no-store`, never an Inertia prop or
// the session.
type Revealed struct {
	Login    string  `json:"login"`
	Password string  `json:"password"`
	Notes    *string `json:"notes"`
}

// Reveal returns the plaintext after the member's current password is checked.
// Each reveal is logged with the credential id and its case, never the value.
func Reveal(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewCredentials()); err != nil {
		return web.Fail(err)
	}
	row, err := find(r)
	if err == nil {
		err = auth.Authorize(r, policies.RevealCredential(&row))
	}
	if err == nil {
		_, err = r.Validate[RevealForm]()
	}
	if err == nil {
		err = record(r, "court_credential.revealed", row.ID, RevealMeta{LegalCaseID: row.LegalCaseID})
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.JSON(revealedOf(&row)).WithHeader("Cache-Control", "no-store").WithHeader("Pragma", "no-cache")
}

func revealedOf(row *models.CourtCredential) Revealed {
	out := Revealed{Login: row.Login.Value, Password: row.Password.Value}
	if row.Notes != nil {
		out.Notes = &row.Notes.Value
	}

	return out
}
