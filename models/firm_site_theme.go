package models

import "time"

// FirmSiteTheme is the website theme of one firm (`firm_site_themes`). Every
// column the database defaults is tagged default so a create keeps the defaults.
type FirmSiteTheme struct {
	ID                   int64     `json:"id"`
	FirmID               int64     `json:"firm_id"`
	PaletteKey           string    `json:"palette_key" db:",default"`
	PrimaryColor         string    `json:"primary_color" db:",default"`
	PrimaryDeepColor     string    `json:"primary_deep_color" db:",default"`
	AccentColor          string    `json:"accent_color" db:",default"`
	AccentOnPrimaryColor string    `json:"accent_on_primary_color" db:",default"`
	SurfaceColor         string    `json:"surface_color" db:",default"`
	TextColor            string    `json:"text_color" db:",default"`
	TextStrongColor      string    `json:"text_strong_color" db:",default"`
	FieldColor           string    `json:"field_color" db:",default"`
	MutedColor           string    `json:"muted_color" db:",default"`
	FontPairKey          string    `json:"font_pair_key" db:",default"`
	LogoPath             *string   `json:"-"`
	LogoMimeType         *string   `json:"-"`
	LogoWidth            *int32    `json:"logo_width"`
	LogoHeight           *int32    `json:"logo_height"`
	FaviconPath          *string   `json:"-"`
	FaviconMimeType      *string   `json:"-"`
	Revision             int64     `json:"revision" db:",default"`
	UpdatedBy            *int64    `json:"updated_by"`
	UpdatedOn            *string   `json:"updated_on"`
	CreatedAt            time.Time `json:"created_at"`
	UpdatedAt            time.Time `json:"updated_at"`
}

// TableName is the real table name.
func (FirmSiteTheme) TableName() string { return "firm_site_themes" }
