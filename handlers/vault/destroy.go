package vault

import (
	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	svc "github.com/luisfelipeluis49/actaz/support/vault"
)

// Destroy soft-deletes a non-retained Vault document after authorization and visibility checks.
func Destroy(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.AccessVaultDocuments()); err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	if err := deleteVisibleDocument(r, id); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Documento removido do Cofre.")
}

func deleteVisibleDocument(r *web.Request, id int64) error {
	doc, _, err := visibleDocumentOrNotFound(r, tenancy.FirmID(r), id)
	if err != nil {
		return err
	}
	if err := auth.Authorize(r, policies.DeleteVaultDocument(&doc)); err != nil {
		return err
	}

	return svc.SoftDelete(r, models.CurrentUser(r).ID, &doc)
}
