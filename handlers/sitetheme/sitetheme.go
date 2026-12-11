// Package sitetheme saves the firm's website theme: palette, font pair, logo
// and favicon. Only the firm's administrators may, and every change checks the
// revision the page showed.
package sitetheme

import (
	"context"
	"errors"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/sitetheme"
	"github.com/luisfelipeluis49/actaz/support/strictform"
)

// Messages (pt-BR) of the theme changes.
const (
	MsgSaved        = "Tema do site salvo."
	MsgReset        = "Tema do site restaurado para o padrão."
	MsgLogoSaved    = "Logotipo atualizado."
	MsgFaviconSaved = "Favicon atualizado."
)

const settingsPath = "/adm/site-identity"

// ThemeForm is PUT /adm/site-identity/{firm_id}/theme. The four colors count
// only for the custom palette; the others derive from them.
type ThemeForm struct {
	PaletteKey    string `json:"palette_key"`
	FontPairKey   string `json:"font_pair_key"`
	PrimaryColor  string `json:"primary_color"`
	AccentColor   string `json:"accent_color"`
	SurfaceColor  string `json:"surface_color"`
	TextColor     string `json:"text_color"`
	ThemeRevision *int64 `json:"theme_revision"`
}

// Authorize sends guests to the login page before the form is validated.
func (ThemeForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires the two keys.
func (f *ThemeForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.PaletteKey, rule.Required), rule.Field(&f.FontPairKey, rule.Required))
}

// ResetForm is POST /adm/site-identity/{firm_id}/theme/reset.
type ResetForm struct {
	ThemeRevision *int64 `json:"theme_revision"`
}

// Authorize sends guests to the login page before the form is validated.
func (ResetForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules has none: the revision is checked against the locked row.
func (f *ResetForm) Rules() validation.Rules { return validation.For(f) }

// authorize resolves the firm in the route and checks the administrator, 404
// for another firm's ID before any 403.
func authorize(r *web.Request) (int64, *web.Response) {
	firmID, err := r.PathInt("firm_id")
	if err != nil {
		return 0, web.Abort(404)
	}

	if err := auth.Authorize(r, policies.ManageSiteIdentity(firmID)); err != nil {
		return 0, web.Fail(err)
	}

	return firmID, nil
}

var themeKeys = []string{
	"palette_key", "font_pair_key", "primary_color", "accent_color", "surface_color", "text_color", "theme_revision",
}

// authorizeKeys is authorize plus the rejection of any body key the form does
// not declare.
func authorizeKeys(r *web.Request, allowed ...string) (int64, *web.Response) {
	firmID, refused := authorize(r)
	if refused != nil {
		return 0, refused
	}

	if key := strictform.Unknown(r, allowed...); key != "" {
		return 0, web.Invalid(key, "Campo desconhecido.")
	}

	return firmID, nil
}

// Update is PUT /adm/site-identity/{firm_id}/theme.
func Update(r *web.Request) *web.Response {
	firmID, refused := authorizeKeys(r, themeKeys...)
	if refused != nil {
		return refused
	}

	form, err := r.Validate[ThemeForm]()
	if err != nil {
		return web.Fail(err)
	}

	colors, invalid := form.colors()
	if invalid != nil {
		return web.Invalid(invalid.Field, invalid.Message)
	}

	return finish(change(r, firmID, form.ThemeRevision, form.saver(firmID, colors)), MsgSaved)
}

// saver is the change that stores the validated colors.
func (f ThemeForm) saver(firmID int64, colors sitetheme.Colors) applyFunc {
	return func(ctx context.Context, _ models.FirmSiteTheme, next, user int64) error {
		return saveColors(ctx, firmID, user, f, colors, next)
	}
}

// colors validates the font pair and the palette, returning the nine tokens.
func (f ThemeForm) colors() (sitetheme.Colors, *sitetheme.FieldError) {
	if _, found := sitetheme.FindFontPair(trim(f.FontPairKey)); !found {
		return sitetheme.Colors{}, &sitetheme.FieldError{Field: "font_pair_key", Message: sitetheme.MsgInvalidFontPair}
	}

	colors, err := sitetheme.ValidateColors(trim(f.PaletteKey), sitetheme.CustomInput{
		Primary: f.PrimaryColor, Accent: f.AccentColor, Surface: f.SurfaceColor, Text: f.TextColor,
	})

	var invalid *sitetheme.FieldError
	if errors.As(err, &invalid) {
		return colors, invalid
	}

	return colors, nil
}

const updateSQL = `UPDATE firm_site_themes SET palette_key = ?, primary_color = ?, primary_deep_color = ?,
	accent_color = ?, accent_on_primary_color = ?, surface_color = ?, text_color = ?, text_strong_color = ?,
	field_color = ?, muted_color = ?, font_pair_key = ?, revision = ?, updated_by = ?, updated_on = ?, updated_at = now()
	WHERE firm_id = ?`

func saveColors(ctx context.Context, firmID, user int64, form ThemeForm, colors sitetheme.Colors, next int64) error {
	palette, font := trim(form.PaletteKey), trim(form.FontPairKey)

	if _, err := db.Exec(ctx, updateSQL, palette, colors.Primary, colors.PrimaryDeep, colors.Accent, colors.AccentOnPrimary,
		colors.Surface, colors.Text, colors.TextStrong, colors.Field, colors.Muted, font, next, user, sitetheme.Today(ctx), firmID); err != nil {
		return err
	}

	return log(ctx, firmID, user, "firm.site_theme_updated", map[string]any{"palette_key": palette, "font_pair_key": font, "revision": next})
}

func trim(value string) string { return strings.TrimSpace(value) }
