package vault

import (
	"fmt"

	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	svc "github.com/luisfelipeluis49/actaz/support/vault"
)

// LifecycleTransitionForm validates GED lifecycle transition requests.
type LifecycleTransitionForm struct {
	ToState               string  `json:"to_state"`
	ExpectedRevision      int64   `json:"expected_revision"`
	Reason                *string `json:"reason"`
	OutsidePlatformSigned bool    `json:"outside_platform_signed"`
}

// Authorize checks lifecycle management permission before validation.
func (LifecycleTransitionForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageVaultLifecycle())
}

// Rules validates transition target and metadata.
func (f *LifecycleTransitionForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ToState, rule.Required.Message("Informe o estado de destino."), rule.Max(24).Message("Estado inválido.")),
		rule.Field(&f.ExpectedRevision, rule.Required.Message("Recarregue a página e tente novamente.")),
		rule.Field(&f.Reason, rule.Max(500).Message("Use até 500 caracteres.")),
	)
}

// ReopenDocumentForm validates reopening a document back to rascunho.
type ReopenDocumentForm struct {
	ExpectedRevision    int64   `json:"expected_revision"`
	Reason              string  `json:"reason"`
	SignedJustification *string `json:"signed_justification"`
}

// Authorize checks lifecycle management permission before validation.
func (ReopenDocumentForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageVaultLifecycle())
}

// Rules validates reopen fields.
func (f *ReopenDocumentForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ExpectedRevision, rule.Required.Message("Recarregue a página e tente novamente.")),
		rule.Field(&f.Reason, rule.Required.Message("Informe o motivo para reabrir o documento."), rule.Max(500).Message("Use até 500 caracteres.")),
		rule.Field(&f.SignedJustification, rule.Max(500).Message("Use até 500 caracteres.")),
	)
}

// LegalHoldForm validates toggling legal hold on a Vault document.
type LegalHoldForm struct {
	Hold             bool    `json:"hold"`
	ExpectedRevision int64   `json:"expected_revision"`
	Reason           *string `json:"reason"`
}

// Authorize checks lifecycle management permission before validation.
func (LegalHoldForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageVaultLifecycle())
}

// Rules validates legal hold fields.
func (f *LegalHoldForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ExpectedRevision, rule.Required.Message("Recarregue a página e tente novamente.")),
		rule.Field(&f.Reason, rule.Max(500).Message("Use até 500 caracteres.")),
	)
}

// TransitionLifecycle advances or returns a Vault document's lifecycle state.
func TransitionLifecycle(r *web.Request) *web.Response {
	form, err := r.Validate[LifecycleTransitionForm]()
	if err != nil {
		return web.Fail(err)
	}
	doc, err := resolveVisibleByPath(r)
	if err != nil {
		return web.Fail(err)
	}
	updated, err := svc.TransitionDocument(r, doc.FirmID, doc.ID, models.CurrentUser(r).ID, svc.TransitionInput{
		ToState: form.ToState, ExpectedRevision: form.ExpectedRevision,
		Reason: form.Reason, OutsidePlatformSigned: form.OutsidePlatformSigned,
	})
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", fmt.Sprintf("Estado atualizado para %s.", updated.LifecycleState))
}

// Reabrir returns an approved, signing, signed, or archived document to rascunho.
func Reabrir(r *web.Request) *web.Response {
	form, err := r.Validate[ReopenDocumentForm]()
	if err != nil {
		return web.Fail(err)
	}
	doc, err := resolveVisibleByPath(r)
	if err != nil {
		return web.Fail(err)
	}
	if _, err := svc.ReabrirDocument(r, doc.FirmID, doc.ID, models.CurrentUser(r).ID, form.ExpectedRevision, form.Reason, form.SignedJustification); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Documento reaberto para rascunho.")
}

// VerifyIntegrity verifies ciphertext integrity and updates the document's integrity status.
func VerifyIntegrity(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewVaultDocuments()); err != nil {
		return web.Fail(err)
	}
	doc, err := resolveVisibleByPath(r)
	if err != nil {
		return web.Fail(err)
	}
	ok, err := svc.VerifyIntegrity(r, doc.FirmID, &doc, models.CurrentUser(r).ID)
	if err != nil {
		return web.Fail(err)
	}
	if !ok {
		return web.Invalid("integrity", "Falha na verificação de integridade: o arquivo armazenado foi adulterado ou está corrompido.")
	}

	return web.Redirect(indexPath).With("status", "Integridade verificada: hash SHA-256 íntegro.")
}

// ToggleLegalHold enables or releases legal_hold on a Vault document.
func ToggleLegalHold(r *web.Request) *web.Response {
	form, err := r.Validate[LegalHoldForm]()
	if err != nil {
		return web.Fail(err)
	}
	doc, err := resolveVisibleByPath(r)
	if err != nil {
		return web.Fail(err)
	}
	if _, err := svc.SetLegalHold(r, doc.FirmID, doc.ID, models.CurrentUser(r).ID, form.ExpectedRevision, form.Hold, form.Reason); err != nil {
		return web.Fail(err)
	}
	msg := "Bloqueio legal (legal hold) removido do documento."
	if form.Hold {
		msg = "Bloqueio legal (legal hold) ativado para o documento."
	}

	return web.Redirect(indexPath).With("status", msg)
}

func resolveVisibleByPath(r *web.Request) (models.VaultDocument, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.VaultDocument{}, httperr.NotFound()
	}
	doc, _, err := visibleDocumentOrNotFound(r, tenancy.FirmID(r), id)

	return doc, err
}
