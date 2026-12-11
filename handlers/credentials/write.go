package credentials

import (
	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// filled is the value of an optional text field, or "" when blank.
func filled(value *string) string {
	if value == nil {
		return ""
	}

	return *value
}

// Store saves a credential. Login and password are required on create.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.CreateCredential()); err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[CredentialForm]()
	if err != nil {
		return web.Fail(err)
	}
	court, refusal := checkedLink(r, form)
	if refusal == nil {
		refusal = firstMissing(r, form)
	}
	if refusal != nil {
		return refusal
	}

	return saved(create(r, form, court), "Credencial salva no cofre.")
}

// saved turns a write's result into the redirect back with its status.
func saved(err error, status string) *web.Response {
	if err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", status)
}

// firstMissing checks the holder and the two required secrets, in the order the
// Rust handler did.
func firstMissing(r *web.Request, form CredentialForm) *web.Response {
	if refusal := checkedHolder(r, form.HolderUserID); refusal != nil {
		return refusal
	}
	if filled(form.PortalLogin) == "" {
		return web.Invalid("portal_login", "Informe o login do portal.")
	}
	if filled(form.PortalPass) == "" {
		return web.Invalid("portal_password", "Informe a senha do portal.")
	}

	return nil
}

func create(r *web.Request, form CredentialForm, court *string) error {
	userID := models.CurrentUser(r).ID
	row := models.CourtCredential{
		FirmID: tenancy.FirmID(r), LegalCaseID: form.LegalCaseID, CourtRef: court, PortalName: form.PortalName,
		CreatedByID: &userID, HolderUserID: form.HolderUserID,
	}
	row.Login.Value, row.Password.Value = filled(form.PortalLogin), filled(form.PortalPass)
	if notes := filled(form.PortalNotes); notes != "" {
		row.Notes = &cryptString{Value: notes}
	}
	if err := model.Create(r, &row); err != nil {
		return err
	}

	return record(r, "court_credential.created", row.ID, CreatedMeta{LegalCaseID: row.LegalCaseID})
}

// changeable loads the credential and checks the member may change it.
func changeable(r *web.Request) (models.CourtCredential, error) {
	row, err := find(r)
	if err == nil {
		err = auth.Authorize(r, policies.ChangeCredential(&row))
	}

	return row, err
}

// checkedUpdate validates the case link and the holder of an update.
func checkedUpdate(r *web.Request, form CredentialForm) (*string, *web.Response) {
	court, refusal := checkedLink(r, form)
	if refusal != nil {
		return nil, refusal
	}

	return court, checkedHolder(r, form.HolderUserID)
}

// Update changes a credential. A blank login, password or notes field keeps the
// stored value (the page never receives them); `portal_clear_notes` removes the
// notes.
func Update(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.CreateCredential()); err != nil {
		return web.Fail(err)
	}
	row, err := changeable(r)
	if err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[CredentialForm]()
	if err != nil {
		return web.Fail(err)
	}
	court, refusal := checkedUpdate(r, form)
	if refusal != nil {
		return refusal
	}

	return saved(apply(r, &row, form, court), "Credencial atualizada.")
}

func apply(r *web.Request, row *models.CourtCredential, form CredentialForm, court *string) error {
	values, fields := changes(row, form, court)
	if err := model.Update(r, row, values); err != nil {
		return err
	}

	return record(r, "court_credential.updated", row.ID, UpdatedMeta{Fields: fields})
}

// Destroy deletes a credential.
func Destroy(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.CreateCredential()); err != nil {
		return web.Fail(err)
	}
	row, err := changeable(r)
	if err == nil {
		err = model.Delete(r, &row)
	}
	if err == nil {
		err = record(r, "court_credential.deleted", row.ID, struct{}{})
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Credencial excluída.")
}
