package credentials

import (
	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"
)

const tooLong = "Use no máximo :max caracteres."

// CredentialForm is the vault form. Field names are prefixed with `portal_` so
// the framework keeps them out of flashed old input. Login and password are
// required on create; on update a blank value keeps the stored one, because the
// page never receives them. It is never bound into a model.
type CredentialForm struct {
	PortalName   string  `json:"portal_name"`
	CourtRef     *string `json:"court_ref"`
	LegalCaseID  *int64  `json:"legal_case_id"`
	HolderUserID *int64  `json:"holder_user_id"`
	PortalLogin  *string `json:"portal_login"`
	PortalPass   *string `json:"portal_password"`
	PortalNotes  *string `json:"portal_notes"`
	ClearNotes   bool    `json:"portal_clear_notes"`
}

// Authorize sends guests to the login page before the form is validated.
func (CredentialForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *CredentialForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.PortalName, rule.Required.Message("Informe o nome do portal."), rule.Max(255).Message(tooLong)),
		rule.Field(&f.CourtRef, rule.Max(40).Message(tooLong)),
		rule.Field(&f.PortalLogin, rule.Max(255).Message(tooLong)),
		rule.Field(&f.PortalPass, rule.Max(255).Message(tooLong)),
		rule.Field(&f.PortalNotes, rule.Max(5000).Message(tooLong)),
	)
}

// RevealForm asks for the member's current password before a credential leaves
// the server.
type RevealForm struct {
	Password string `json:"password"`
}

// Authorize sends guests to the login page before the form is validated.
func (RevealForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires the member's own password.
func (f *RevealForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Password,
			rule.Required.Message("Informe sua senha para revelar a credencial."),
			auth.CurrentPassword.Message("Senha incorreta.")),
	)
}
