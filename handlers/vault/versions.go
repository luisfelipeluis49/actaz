package vault

import (
	"bytes"
	"database/sql"
	"errors"
	"fmt"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	svc "github.com/luisfelipeluis49/actaz/support/vault"
)

// StoreVersionForm validates uploading a new version of an existing Vault document.
type StoreVersionForm struct {
	ExpectedRevision int64       `json:"expected_revision"`
	ChangeNote       *string     `json:"change_note"`
	File             *web.Upload `json:"file"`
}

// Authorize checks upload permission before validation or body access.
func (StoreVersionForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.UploadVaultDocument())
}

// Rules validates version upload fields.
func (f *StoreVersionForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ExpectedRevision, rule.Required.Message("Recarregue a página e tente novamente.")),
		rule.Field(&f.ChangeNote, rule.Max(500).Message("Use até 500 caracteres.")),
		rule.Field(&f.File, rule.Required.Message("Anexe o arquivo da nova versão.")),
	)
}

// RestoreVersionForm validates restoring an older version as a new version.
type RestoreVersionForm struct {
	ExpectedRevision int64   `json:"expected_revision"`
	ChangeNote       *string `json:"change_note"`
}

// Authorize checks upload permission before validation.
func (RestoreVersionForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.UploadVaultDocument())
}

// Rules validates restore version fields.
func (f *RestoreVersionForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ExpectedRevision, rule.Required.Message("Recarregue a página e tente novamente.")),
		rule.Field(&f.ChangeNote, rule.Max(500).Message("Use até 500 caracteres.")),
	)
}

// DownloadVersion decrypts and streams a specific non-erased version of a visible document.
func DownloadVersion(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewVaultDocuments()); err != nil {
		return web.Fail(err)
	}
	id, versionID, err := pathIDAndVersion(r)
	if err != nil {
		return web.Fail(err)
	}
	doc, c, err := visibleDocumentOrNotFound(r, tenancy.FirmID(r), id)
	if err != nil {
		return web.Fail(err)
	}
	ver, err := findDocumentVersion(r, doc.FirmID, doc.ID, versionID)
	if err != nil {
		return web.Fail(err)
	}

	return streamVersionDownload(r, &doc, c, &ver)
}

func streamVersionDownload(r *web.Request, doc *models.VaultDocument, c *models.LegalCase, ver *models.VaultDocumentVersion) *web.Response {
	data, err := svc.ReadVersionBytes(r, ver)
	if err != nil {
		return web.Fail(err)
	}
	if err := recordVersionDownloadAudit(r, doc, c); err != nil {
		return web.Fail(err)
	}
	ext := versionExtension(doc.ID, ver.MimeType)
	name := fmt.Sprintf("documento-%d-v%d.%s", doc.ID, ver.VersionNumber, ext)

	return web.Attachment(name, bytes.NewReader(data)).
		WithHeader("Content-Type", ver.MimeType).
		WithHeader("X-Content-Type-Options", "nosniff").
		WithHeader("Cache-Control", "private, no-store")
}

func recordVersionDownloadAudit(r *web.Request, doc *models.VaultDocument, c *models.LegalCase) error {
	userID := models.CurrentUser(r).ID
	if err := svc.RecordAccess(r, doc.FirmID, doc.ID, userID, "download"); err != nil {
		return err
	}
	if err := logConfidentialDownload(r, doc, c, userID); err != nil {
		return err
	}
	if c != nil {
		return legalcase.RecordView(r, c, userID, models.SurfaceVault)
	}

	return nil
}

// StoreVersion encrypts and attaches a new version to an existing Vault document.
func StoreVersion(r *web.Request) *web.Response {
	form, err := r.Validate[StoreVersionForm]()
	if err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	doc, _, err := visibleDocumentOrNotFound(r, tenancy.FirmID(r), id)
	if err != nil {
		return web.Fail(err)
	}

	return saveNewVersion(r, &doc, form)
}

func saveNewVersion(r *web.Request, doc *models.VaultDocument, form StoreVersionForm) *web.Response {
	data, err := readUploadBytes(form.File)
	if err != nil {
		return web.Fail(err)
	}
	ver, err := svc.UploadNewVersion(r, doc.FirmID, doc.ID, models.CurrentUser(r).ID, form.ExpectedRevision, data, form.ChangeNote)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", fmt.Sprintf("Versão v%d salva no Cofre.", ver.VersionNumber))
}

// RestoreVersion copies a prior version's verified bytes into a new version.
func RestoreVersion(r *web.Request) *web.Response {
	form, err := r.Validate[RestoreVersionForm]()
	if err != nil {
		return web.Fail(err)
	}
	id, versionID, err := pathIDAndVersion(r)
	if err != nil {
		return web.Fail(err)
	}
	doc, _, err := visibleDocumentOrNotFound(r, tenancy.FirmID(r), id)
	if err != nil {
		return web.Fail(err)
	}
	ver, err := svc.RestoreVersion(r, doc.FirmID, doc.ID, versionID, models.CurrentUser(r).ID, form.ExpectedRevision, form.ChangeNote)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", fmt.Sprintf("Versão restaurada como v%d.", ver.VersionNumber))
}

func pathIDAndVersion(r *web.Request) (int64, int64, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return 0, 0, httperr.NotFound()
	}
	versionID, err := r.PathInt("version_id")
	if err != nil {
		return 0, 0, httperr.NotFound()
	}

	return id, versionID, nil
}

func findDocumentVersion(r *web.Request, firmID, docID, versionID int64) (models.VaultDocumentVersion, error) {
	ver, err := model.Query[models.VaultDocumentVersion]().
		WhereEq("firm_id", firmID).WhereEq("document_id", docID).WhereEq("id", versionID).
		WhereNull("erased_at").First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return models.VaultDocumentVersion{}, httperr.NotFound()
	}

	return ver, err
}

func versionExtension(docID int64, mimeType string) string {
	full := svc.DownloadName(docID, mimeType)
	if idx := strings.LastIndex(full, "."); idx >= 0 {
		return full[idx+1:]
	}

	return "bin"
}
