package sitetheme

import (
	"context"

	"go.laravel.com/db"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sitetheme"
)

const resetSQL = `UPDATE firm_site_themes SET palette_key = ?, primary_color = ?, primary_deep_color = ?,
	accent_color = ?, accent_on_primary_color = ?, surface_color = ?, text_color = ?, text_strong_color = ?,
	field_color = ?, muted_color = ?, font_pair_key = ?, logo_path = NULL, logo_mime_type = NULL, logo_width = NULL,
	logo_height = NULL, favicon_path = NULL, favicon_mime_type = NULL, revision = ?, updated_by = ?, updated_on = ?,
	updated_at = now() WHERE firm_id = ?`

// Reset is POST /adm/site-identity/{firm_id}/theme/reset: the Figma defaults,
// without logo or favicon. The stored files are deleted once the change commits.
func Reset(r *web.Request) *web.Response {
	firmID, refused := authorizeKeys(r, "theme_revision")
	if refused != nil {
		return refused
	}

	form, err := r.Validate[ResetForm]()
	if err != nil {
		return web.Fail(err)
	}

	return finish(resetTheme(r, firmID, form.ThemeRevision), MsgReset)
}

// resetTheme restores the defaults and, once that commits, deletes the files.
func resetTheme(r *web.Request, firmID int64, revision *int64) outcome {
	var old models.FirmSiteTheme

	result := change(r, firmID, revision, func(ctx context.Context, current models.FirmSiteTheme, next, user int64) error {
		old = current

		return resetRow(ctx, firmID, user, next)
	})
	if result.err == nil && !result.stale {
		sitetheme.DeleteAsset(r, old.LogoPath)
		sitetheme.DeleteAsset(r, old.FaviconPath)
	}

	return result
}

func resetRow(ctx context.Context, firmID, user, next int64) error {
	defaults := sitetheme.Default().Colors

	if _, err := db.Exec(ctx, resetSQL, sitetheme.DefaultPaletteKey, defaults.Primary, defaults.PrimaryDeep, defaults.Accent,
		defaults.AccentOnPrimary, defaults.Surface, defaults.Text, defaults.TextStrong, defaults.Field, defaults.Muted,
		sitetheme.DefaultFontPairKey, next, user, sitetheme.Today(ctx), firmID); err != nil {
		return err
	}

	return log(ctx, firmID, user, "firm.site_theme_reset", map[string]any{"revision": next})
}
