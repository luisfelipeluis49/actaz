// Package signatures serves the Assinaturas handlers (#67, ADR 0068).
package signatures

import (
	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/policies"
)

const (
	indexPath = "/erp/juridico/assinaturas"
	maxRows   = 200
)

// Filters parses query parameters for GET /erp/juridico/assinaturas.
type Filters struct {
	Request *int64 `query:"request"`
}

// StoreForm validates POST /erp/juridico/assinaturas.
type StoreForm struct {
	VaultDocumentID string `json:"vault_document_id" form:"vault_document_id"`
	Signers         string `json:"signers" form:"signers"`
}

// Authorize checks `assinaturas.gerir` before validation.
func (StoreForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageSignatures())
}

// Rules validates signature request creation fields.
func (s *StoreForm) Rules() validation.Rules {
	return validation.For(s,
		rule.Field(&s.VaultDocumentID, rule.Required),
		rule.Field(&s.Signers, rule.Required),
	)
}

// SendForm validates POST /erp/juridico/assinaturas/{id}/envio.
type SendForm struct {
	Revision        string `json:"revision" form:"revision"`
	ConfirmedSHA256 string `json:"confirmed_sha256" form:"confirmed_sha256"`
}

// Authorize checks `assinaturas.gerir` before validation.
func (SendForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageSignatures())
}

// Rules validates signature send fields.
func (s *SendForm) Rules() validation.Rules {
	return validation.For(s,
		rule.Field(&s.Revision, rule.Required),
		rule.Field(&s.ConfirmedSHA256, rule.Required),
	)
}

// RevisionForm validates POST /erp/juridico/assinaturas/{id}/cancelamento.
type RevisionForm struct {
	Revision string `json:"revision" form:"revision"`
}

// Authorize checks `assinaturas.gerir` before validation.
func (RevisionForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageSignatures())
}

// Rules validates revision field.
func (f *RevisionForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Revision, rule.Required))
}
