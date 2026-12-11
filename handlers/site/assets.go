package site

import (
	"errors"
	"strconv"

	"go.laravel.com/model"
	"go.laravel.com/storage"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sitetheme"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Logo serves the logo of the firm the host resolves to.
func Logo(r *web.Request) *web.Response { return serve(r, sitetheme.Logo) }

// Favicon serves the favicon of the firm the host resolves to.
func Favicon(r *web.Request) *web.Response { return serve(r, sitetheme.Favicon) }

// serve answers a public asset by host, so one firm's logo never shows on
// another firm's site. A ?v= that equals the stored revision is immutable.
func serve(r *web.Request, kind sitetheme.Kind) *web.Response {
	firm, err := tenancy.PublicFirm(r)
	if err != nil {
		return web.Fail(err)
	}

	if firm == nil {
		return web.Abort(404)
	}

	return respond(r, firm.ID, kind)
}

func respond(r *web.Request, firmID int64, kind sitetheme.Kind) *web.Response {
	row, err := model.Query[models.FirmSiteTheme]().WhereEq("firm_id", firmID).First(r)
	if err != nil {
		return NotFoundOr(err)
	}

	content, mime, err := ReadAsset(r, &row, kind)
	if err != nil {
		return NotFoundOr(err)
	}

	return web.Text(string(content)).WithHeader("Content-Type", mime).
		WithHeader("X-Content-Type-Options", "nosniff").WithHeader("Vary", "Host").
		WithHeader("Cache-Control", cacheControl(r, row.Revision))
}

// cacheControl makes the response immutable only when the URL names the stored
// revision, so a replaced image is fetched again.
func cacheControl(r *web.Request, revision int64) string {
	version, err := strconv.ParseInt(r.URL.Query().Get("v"), 10, 64)
	if err == nil && version == revision {
		return "public, max-age=31536000, immutable"
	}

	return "public, max-age=3600"
}

// ReadAsset loads the stored image of kind and its MIME type. A theme without
// that image, or a missing file, is sql.ErrNoRows-like: callers answer 404.
func ReadAsset(r *web.Request, row *models.FirmSiteTheme, kind sitetheme.Kind) ([]byte, string, error) {
	path, mime := row.LogoPath, row.LogoMimeType
	if kind == sitetheme.Favicon {
		path, mime = row.FaviconPath, row.FaviconMimeType
	}

	if path == nil {
		return nil, "", errNoAsset
	}

	content, err := storage.Use(sitetheme.DiskName).Get(r, *path)
	if err != nil {
		return nil, "", errNoAsset
	}

	return content, mimeOrPNG(mime), nil
}

func mimeOrPNG(mime *string) string {
	if mime == nil {
		return "image/png"
	}

	return *mime
}

var errNoAsset = errors.New("site asset not found")

// NotFoundOr answers 404 for a missing row or file and fails with any other error.
func NotFoundOr(err error) *web.Response {
	if isNoRows(err) || errors.Is(err, errNoAsset) {
		return web.Abort(404)
	}

	return web.Fail(err)
}
