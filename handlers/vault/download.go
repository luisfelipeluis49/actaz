package vault

import (
	"bytes"

	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	svc "github.com/luisfelipeluis49/actaz/support/vault"
)

// Download decrypts and streams a visible Vault document with nosniff and no-store headers.
func Download(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewVaultDocuments()); err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	doc, c, err := visibleDocumentOrNotFound(r, tenancy.FirmID(r), id)
	if err != nil {
		return web.Fail(err)
	}
	data, err := readAndAuditDownload(r, &doc, c)
	if err != nil {
		return web.Fail(err)
	}
	return streamDownload(&doc, data)
}

func streamDownload(doc *models.VaultDocument, data []byte) *web.Response {
	return web.Attachment(svc.DownloadName(doc.ID, doc.MimeType), bytes.NewReader(data)).
		WithHeader("Content-Type", doc.MimeType).
		WithHeader("X-Content-Type-Options", "nosniff").
		WithHeader("Cache-Control", "private, no-store")
}

func readAndAuditDownload(r *web.Request, doc *models.VaultDocument, c *models.LegalCase) ([]byte, error) {
	data, err := svc.Contents(r, doc)
	if err != nil {
		return nil, err
	}
	userID := models.CurrentUser(r).ID
	if err := svc.RecordAccess(r, doc.FirmID, doc.ID, userID, "download"); err != nil {
		return nil, err
	}
	if err := logConfidentialDownload(r, doc, c, userID); err != nil {
		return nil, err
	}
	if c != nil {
		return data, legalcase.RecordView(r, c, userID, models.SurfaceVault)
	}

	return data, nil
}

func logConfidentialDownload(r *web.Request, doc *models.VaultDocument, c *models.LegalCase, userID int64) error {
	if doc.ConfidentialityLevel == models.LevelConfidential ||
		(c != nil && !c.IsSealed && c.ConfidentialityLevel == models.LevelConfidential) {
		return svc.RecordConfidentialAccess(r, doc.FirmID, doc.ID, doc.LegalCaseID, userID, "download")
	}

	return nil
}
