package sitetheme

import (
	"context"
	"io"

	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/handlers/site"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sitetheme"
)

// LogoForm is POST /adm/site-identity/{firm_id}/theme/logo (multipart).
type LogoForm struct {
	Logo          *web.Upload `json:"logo"`
	ThemeRevision *int64      `json:"theme_revision"`
}

// FaviconForm is POST /adm/site-identity/{firm_id}/theme/favicon (multipart).
type FaviconForm struct {
	Favicon       *web.Upload `json:"favicon"`
	ThemeRevision *int64      `json:"theme_revision"`
}

// Authorize lets the request through: the route group already needs a session.
func (LogoForm) Authorize(*web.Request) error { return nil }

// Authorize lets the request through: the route group already needs a session.
func (FaviconForm) Authorize(*web.Request) error { return nil }

// Rules requires the file; its content is checked by sitetheme.Sanitize.
func (f *LogoForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Logo, rule.Required.Message(sitetheme.MsgImageEmpty)))
}

// Rules requires the file; its content is checked by sitetheme.Sanitize.
func (f *FaviconForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Favicon, rule.Required.Message(sitetheme.MsgImageEmpty)))
}

// UploadLogo is POST /adm/site-identity/{firm_id}/theme/logo.
func UploadLogo(r *web.Request) *web.Response {
	firmID, refused := authorize(r)
	if refused != nil {
		return refused
	}

	form, err := r.Validate[LogoForm]()
	if err != nil {
		return web.Fail(err)
	}

	return upload(r, firmID, sitetheme.Logo, form.Logo, form.ThemeRevision, MsgLogoSaved)
}

// UploadFavicon is POST /adm/site-identity/{firm_id}/theme/favicon.
func UploadFavicon(r *web.Request) *web.Response {
	firmID, refused := authorize(r)
	if refused != nil {
		return refused
	}

	form, err := r.Validate[FaviconForm]()
	if err != nil {
		return web.Fail(err)
	}

	return upload(r, firmID, sitetheme.Favicon, form.Favicon, form.ThemeRevision, MsgFaviconSaved)
}

// upload re-encodes the image (dropping EXIF and any hidden chunk), stores it
// under a random name and swaps it in. A refused change deletes the new file.
func upload(r *web.Request, firmID int64, kind sitetheme.Kind, file *web.Upload, revision *int64, status string) *web.Response {
	clean, invalid := sanitize(file, kind)
	if invalid != nil {
		return web.Invalid(invalid.Field, invalid.Message)
	}

	path, err := sitetheme.StoreAsset(r, firmID, kind, clean.Bytes)
	if err != nil {
		return web.Fail(err)
	}

	return finish(swapIn(r, firmID, kind, path, clean, revision), status)
}

// swapIn points the theme at the new file; the replaced one is deleted after
// the commit, the new one when the change is refused.
func swapIn(r *web.Request, firmID int64, kind sitetheme.Kind, path string, clean sitetheme.Sanitized, revision *int64) outcome {
	var old *string

	result := change(r, firmID, revision, func(ctx context.Context, current models.FirmSiteTheme, next, user int64) error {
		old = currentPath(current, kind)

		return swapAsset(ctx, firmID, user, kind, path, clean, next)
	})
	if result.err != nil || result.stale {
		sitetheme.DeleteAsset(r, &path)

		return result
	}

	sitetheme.DeleteAsset(r, old)

	return result
}

// sanitize reads the upload up to the kind's limit plus one byte, so an
// oversized file is refused without being read whole.
func sanitize(file *web.Upload, kind sitetheme.Kind) (sitetheme.Sanitized, *sitetheme.FieldError) {
	opened, err := file.Open()
	if err != nil {
		return sitetheme.Sanitized{}, &sitetheme.FieldError{Field: kind.Field, Message: sitetheme.MsgImageCorrupt}
	}

	defer func() { _ = opened.Close() }()

	data, err := io.ReadAll(io.LimitReader(opened, int64(kind.MaxBytes)+1))
	if err != nil {
		return sitetheme.Sanitized{}, &sitetheme.FieldError{Field: kind.Field, Message: sitetheme.MsgImageCorrupt}
	}

	return sitetheme.Sanitize(data, kind)
}

func currentPath(current models.FirmSiteTheme, kind sitetheme.Kind) *string {
	if kind == sitetheme.Favicon {
		return current.FaviconPath
	}

	return current.LogoPath
}

const (
	logoSQL = `UPDATE firm_site_themes SET logo_path = ?, logo_mime_type = ?, logo_width = ?, logo_height = ?,
		revision = ?, updated_by = ?, updated_on = ?, updated_at = now() WHERE firm_id = ?`
	faviconSQL = `UPDATE firm_site_themes SET favicon_path = ?, favicon_mime_type = ?, revision = ?, updated_by = ?,
		updated_on = ?, updated_at = now() WHERE firm_id = ?`
)

func swapAsset(ctx context.Context, firmID, user int64, kind sitetheme.Kind, path string, clean sitetheme.Sanitized, next int64) error {
	var err error

	today, action := sitetheme.Today(ctx), "firm.site_theme_logo_updated"

	if kind == sitetheme.Favicon {
		action = "firm.site_theme_favicon_updated"
		_, err = db.Exec(ctx, faviconSQL, path, clean.Mime, next, user, today, firmID)
	} else {
		_, err = db.Exec(ctx, logoSQL, path, clean.Mime, clean.Width, clean.Height, next, user, today, firmID)
	}

	if err != nil {
		return err
	}

	return log(ctx, firmID, user, action, map[string]any{"revision": next})
}

// ShowLogo serves the firm's logo to its administrators, never cached.
func ShowLogo(r *web.Request) *web.Response { return show(r, sitetheme.Logo) }

// ShowFavicon serves the firm's favicon to its administrators, never cached.
func ShowFavicon(r *web.Request) *web.Response { return show(r, sitetheme.Favicon) }

func show(r *web.Request, kind sitetheme.Kind) *web.Response {
	firmID, refused := authorize(r)
	if refused != nil {
		return refused
	}

	row, err := model.Query[models.FirmSiteTheme]().WhereEq("firm_id", firmID).First(r)
	if err != nil {
		return site.NotFoundOr(err)
	}

	content, mime, err := site.ReadAsset(r, &row, kind)
	if err != nil {
		return site.NotFoundOr(err)
	}

	return web.Text(string(content)).WithHeader("Content-Type", mime).
		WithHeader("X-Content-Type-Options", "nosniff").WithHeader("Cache-Control", "private, no-store")
}
