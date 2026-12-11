// Package sitetheme resolves the firm-scoped website theme (#63, ADR 0059):
// palette tokens, self-hosted font pairs, public asset URLs, deterministic
// WCAG 2.1 AA contrast validation and EXIF-stripping image re-encoding.
package sitetheme

// DiskName is the storage disk of the public logos and favicons (#63, ADR 0059),
// separate from the Vault.
const DiskName = "public_site_assets"

// Palette and font keys the theme tables and the forms use.
const (
	DefaultPaletteKey  = "default"
	CustomPaletteKey   = "custom"
	DefaultFontPairKey = "dm_serif_dm_sans"
)

// Colors are the nine tokens of a theme, in the JSON keys of the Rust app.
type Colors struct {
	Primary         string `json:"primary"`
	PrimaryDeep     string `json:"primary_deep"`
	Accent          string `json:"accent"`
	AccentOnPrimary string `json:"accent_on_primary"`
	Surface         string `json:"surface"`
	Text            string `json:"text"`
	TextStrong      string `json:"text_strong"`
	Field           string `json:"field"`
	Muted           string `json:"muted"`
}

// PalettePreset is one of the named palettes of the admin form.
type PalettePreset struct {
	Key    string `json:"key"`
	Label  string `json:"label"`
	Colors Colors `json:"colors"`
}

// FontPairPreset is one of the self-hosted font pairs.
type FontPairPreset struct {
	Key     string `json:"key"`
	Label   string `json:"label"`
	Display string `json:"display"`
	Body    string `json:"body"`
}

// PalettePresets lists the palettes; the first is the Figma default.
var PalettePresets = []PalettePreset{
	{"default", "Clássico (Marinho & Dourado)", Colors{
		"#1e2e45", "#172435", "#9a9162", "#9e9566", "#e8e9e1", "#3a3a38", "#1a1a1a", "#022a3a", "#777777"}},
	{"forest_ochre", "Verde Musgo & Ocre", Colors{
		"#1a332a", "#12241d", "#9e7c38", "#b89958", "#f2f2ec", "#2f3330", "#141715", "#152922", "#5f6660"}},
	{"burgundy_ivory", "Bordô & Marfim", Colors{
		"#421c24", "#2e1218", "#a37c36", "#c49f5e", "#f7f4ef", "#362e30", "#1a1415", "#36171d", "#695f61"}},
	{"charcoal_sage", "Grafite & Sálvia", Colors{
		"#222629", "#16191b", "#6d9178", "#8aad97", "#f0f2ef", "#2e3330", "#141715", "#1c211e", "#5c635f"}},
}

// FontPairPresets lists the font pairs; the first is the default.
var FontPairPresets = []FontPairPreset{
	{"dm_serif_dm_sans", "DM Serif Display & DM Sans (Padrão)",
		"'DM Serif Display', ui-serif, Georgia, serif", "'DM Sans', ui-sans-serif, system-ui, sans-serif"},
	{"instrument", "Instrument Serif & Instrument Sans",
		"'Instrument Serif', ui-serif, Georgia, serif", "'Instrument Sans', ui-sans-serif, system-ui, sans-serif"},
	{"playfair_source_sans", "Playfair Display & Source Sans 3",
		"'Playfair Display', ui-serif, Georgia, serif", "'Source Sans 3', ui-sans-serif, system-ui, sans-serif"},
	{"cormorant_inter", "Cormorant Garamond & Inter",
		"'Cormorant Garamond', ui-serif, Georgia, serif", "'Inter', ui-sans-serif, system-ui, sans-serif"},
}

// FindPalette returns the preset named key.
func FindPalette(key string) (PalettePreset, bool) {
	for _, preset := range PalettePresets {
		if preset.Key == key {
			return preset, true
		}
	}

	return PalettePreset{}, false
}

// FindFontPair returns the font pair named key.
func FindFontPair(key string) (FontPairPreset, bool) {
	for _, preset := range FontPairPresets {
		if preset.Key == key {
			return preset, true
		}
	}

	return FontPairPreset{}, false
}
