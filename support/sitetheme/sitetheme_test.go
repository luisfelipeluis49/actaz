package sitetheme_test

import (
	"bytes"
	"encoding/binary"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/sitetheme"
)

// Rust: default_theme_matches_figma_tokens.
func TestTheDefaultThemeMatchesTheFigmaTokens(t *testing.T) {
	t.Parallel()

	theme := sitetheme.Default()
	want := sitetheme.Colors{
		Primary: "#1e2e45", PrimaryDeep: "#172435", Accent: "#9a9162", AccentOnPrimary: "#9e9566",
		Surface: "#e8e9e1", Text: "#3a3a38", TextStrong: "#1a1a1a", Field: "#022a3a", Muted: "#777777",
	}

	if theme.Colors != want || theme.FontPairKey != "dm_serif_dm_sans" {
		t.Fatalf("default theme = %+v", theme)
	}
}

func rgb(t *testing.T, hex string) sitetheme.RGB {
	t.Helper()

	color, ok := sitetheme.ParseHex(hex)
	if !ok {
		t.Fatalf("bad hex %q", hex)
	}

	return color
}

// Rust: all_non_default_presets_pass_wcag_aa_contrast (WCAG 2.1 SC 1.4.3 and 1.4.11).
func TestAllNonDefaultPresetsPassWCAGAAContrast(t *testing.T) {
	t.Parallel()

	white := sitetheme.RGB{R: 255, G: 255, B: 255}

	for _, preset := range sitetheme.PalettePresets[1:] {
		for name, ok := range contrastChecks(t, preset.Colors, white) {
			if !ok {
				t.Errorf("preset %s: %s failed", preset.Key, name)
			}
		}
	}
}

func contrastChecks(t *testing.T, c sitetheme.Colors, white sitetheme.RGB) map[string]bool {
	t.Helper()

	return map[string]bool{
		"text on surface":           sitetheme.ContrastRatio(rgb(t, c.Text), rgb(t, c.Surface)) >= 4.5,
		"white on primary":          sitetheme.ContrastRatio(white, rgb(t, c.Primary)) >= 4.5,
		"accent on surface":         sitetheme.ContrastRatio(rgb(t, c.Accent), rgb(t, c.Surface)) >= 3.0,
		"text_strong on accent":     sitetheme.ContrastRatio(rgb(t, c.TextStrong), rgb(t, c.Accent)) >= 4.5,
		"accent_on_primary/primary": sitetheme.ContrastRatio(rgb(t, c.AccentOnPrimary), rgb(t, c.Primary)) >= 4.5,
	}
}

// Rust: custom_hex_validation_rejects_css_injection_and_low_contrast.
func TestCustomHexValidationRejectsCSSInjectionAndLowContrast(t *testing.T) {
	t.Parallel()

	assertHexNormalizing(t)

	cases := []sitetheme.CustomInput{
		{Primary: "#1e2e45", Accent: "#7a6830", Surface: "#ffffff", Text: "#cccccc"}, // text on surface
		{Primary: "#eeeeee", Accent: "#7a6830", Surface: "#ffffff", Text: "#1a1a1a"}, // white on primary
		{Primary: "#1e2e45", Accent: "#eeeeee", Surface: "#ffffff", Text: "#1a1a1a"}, // accent on surface
		{Primary: "#1e2e45", Accent: "#3a3a38", Surface: "#ffffff", Text: "#1a1a1a"}, // text_strong on accent
	}
	for _, input := range cases {
		if _, err := sitetheme.ValidateColors("custom", input); err == nil {
			t.Fatalf("%+v accepted", input)
		}
	}
}

func assertHexNormalizing(t *testing.T) {
	t.Helper()

	for _, bad := range []string{"#1e2e45; background: url(x)", "red", "#fff"} {
		if sitetheme.NormalizeHex(bad) != "" {
			t.Fatalf("%q accepted", bad)
		}
	}

	if sitetheme.NormalizeHex(" #1E2E45 ") != "#1e2e45" {
		t.Fatal("normalize failed")
	}
}

// Rust: decompression_bomb_png_is_rejected_before_pixel_allocation.
func TestADecompressionBombPNGIsRejectedBeforePixelAllocation(t *testing.T) {
	t.Parallel()

	var ihdr bytes.Buffer
	_ = binary.Write(&ihdr, binary.BigEndian, [2]uint32{50_000, 50_000})
	ihdr.Write([]byte{8, 6, 0, 0, 0})

	png := []byte("\x89PNG\r\n\x1a\n")
	png = binary.BigEndian.AppendUint32(png, uint32(ihdr.Len()))
	png = append(png, "IHDR"...)
	png = append(png, ihdr.Bytes()...)
	png = append(png, 0, 0, 0, 0)

	if _, err := sitetheme.Sanitize(png, sitetheme.Logo); err == nil {
		t.Fatal("a 50000x50000 PNG header was accepted")
	}
}
