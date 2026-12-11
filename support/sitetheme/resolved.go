package sitetheme

import (
	"fmt"

	"github.com/luisfelipeluis49/actaz/models"
)

// Resolved is the `siteTheme` prop and the admin `theme` prop.
type Resolved struct {
	PaletteKey  string  `json:"palette_key"`
	Colors      Colors  `json:"colors"`
	FontPairKey string  `json:"font_pair_key"`
	FontDisplay string  `json:"font_display"`
	FontBody    string  `json:"font_body"`
	LogoURL     *string `json:"logo_url"`
	LogoWidth   *int32  `json:"logo_width"`
	LogoHeight  *int32  `json:"logo_height"`
	FaviconURL  *string `json:"favicon_url"`
	Revision    int64   `json:"revision"`
	UpdatedOn   *string `json:"updated_on"`
}

// Default is the Figma theme a firm without a row gets.
func Default() Resolved {
	font := FontPairPresets[0]

	return Resolved{
		PaletteKey: PalettePresets[0].Key, Colors: PalettePresets[0].Colors, FontPairKey: font.Key,
		FontDisplay: font.Display, FontBody: font.Body,
	}
}

// FromModel resolves a stored row. A row with any malformed color falls back to
// the default theme, so stored data can never inject CSS. publicRoutes picks
// the asset URLs: the public ones or the admin ones of firmID.
func FromModel(row *models.FirmSiteTheme, publicRoutes bool, firmID int64) Resolved {
	colors, ok := storedColors(row)
	if !ok {
		return Default()
	}

	font, found := FindFontPair(row.FontPairKey)
	if !found {
		font = FontPairPresets[0]
	}

	return Resolved{
		PaletteKey: knownPalette(row.PaletteKey), Colors: colors, FontPairKey: font.Key, FontDisplay: font.Display, FontBody: font.Body,
		LogoURL:   assetURL(row.LogoPath, "logo", row.Revision, publicRoutes, firmID),
		LogoWidth: row.LogoWidth, LogoHeight: row.LogoHeight,
		FaviconURL: assetURL(row.FaviconPath, "favicon", row.Revision, publicRoutes, firmID),
		Revision:   row.Revision, UpdatedOn: row.UpdatedOn,
	}
}

// knownPalette keeps a stored key only when it is a preset or the custom one.
func knownPalette(key string) string {
	if _, known := FindPalette(key); known || key == CustomPaletteKey {
		return key
	}

	return DefaultPaletteKey
}

func assetURL(path *string, kind string, revision int64, public bool, firmID int64) *string {
	if path == nil {
		return nil
	}

	url := fmt.Sprintf("/adm/site-identity/%d/theme/%s?v=%d", firmID, kind, revision)
	if public {
		url = fmt.Sprintf("/site-assets/%s?v=%d", kind, revision)
	}

	return &url
}

func storedColors(row *models.FirmSiteTheme) (Colors, bool) {
	values := []string{
		row.PrimaryColor, row.PrimaryDeepColor, row.AccentColor, row.AccentOnPrimaryColor, row.SurfaceColor,
		row.TextColor, row.TextStrongColor, row.FieldColor, row.MutedColor,
	}
	for index, value := range values {
		if values[index] = NormalizeHex(value); values[index] == "" {
			return Colors{}, false
		}
	}

	return Colors{values[0], values[1], values[2], values[3], values[4], values[5], values[6], values[7], values[8]}, true
}
