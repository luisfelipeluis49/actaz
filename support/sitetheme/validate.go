package sitetheme

// Messages (pt-BR) of the theme validation errors.
const (
	MsgInvalidPalette    = "Selecione uma paleta de cores válida."
	MsgInvalidFontPair   = "Selecione uma combinação de fontes válida."
	MsgInvalidHex        = "Informe uma cor hexadecimal válida no formato #RRGGBB."
	MsgContrastTextBg    = "O contraste entre o texto e o fundo deve ser de pelo menos 4,5:1 (WCAG AA)."
	MsgContrastTextPrim  = "O contraste entre o texto branco e a cor primária deve ser de pelo menos 4,5:1 (WCAG AA)."
	MsgContrastAccentBg  = "O contraste entre a cor de destaque e o fundo deve ser de pelo menos 3,0:1 (WCAG AA)."
	MsgContrastTextAccnt = "O contraste entre o texto do botão e a cor de destaque deve ser de pelo menos 4,5:1 (WCAG AA)."
)

// FieldError names the form field a validation message belongs to.
type FieldError struct{ Field, Message string }

func (e *FieldError) Error() string { return e.Field + ": " + e.Message }

// CustomInput is the four colors an administrator picks for a custom palette.
type CustomInput struct{ Primary, Accent, Surface, Text string }

// ValidateColors returns the nine tokens for paletteKey. A preset ignores
// custom; "custom" checks WCAG 2.1 AA contrast and derives the other tokens.
func ValidateColors(paletteKey string, custom CustomInput) (Colors, error) {
	if paletteKey != CustomPaletteKey {
		preset, found := FindPalette(paletteKey)
		if !found {
			return Colors{}, &FieldError{Field: "palette_key", Message: MsgInvalidPalette}
		}

		return preset.Colors, nil
	}

	picked, err := parseCustom(custom)
	if err != nil {
		return Colors{}, err
	}

	return deriveCustom(picked)
}

type pickedColors struct{ primary, accent, surface, text RGB }

func parseCustom(in CustomInput) (pickedColors, error) {
	fields := []struct {
		name  string
		value string
	}{{"primary_color", in.Primary}, {"accent_color", in.Accent}, {"surface_color", in.Surface}, {"text_color", in.Text}}
	parsed := make([]RGB, 0, len(fields))

	for _, field := range fields {
		color, ok := ParseHex(field.value)
		if !ok {
			return pickedColors{}, &FieldError{Field: field.name, Message: MsgInvalidHex}
		}

		parsed = append(parsed, color)
	}

	return pickedColors{parsed[0], parsed[1], parsed[2], parsed[3]}, nil
}

func deriveCustom(c pickedColors) (Colors, error) {
	strong := scale(c.text, 0.5)
	if invalid := checkContrast(c, strong); invalid != nil {
		return Colors{}, invalid
	}

	return Colors{
		Primary: c.primary.Hex(), PrimaryDeep: scale(c.primary, 0.78).Hex(), Accent: c.accent.Hex(),
		AccentOnPrimary: accentOnPrimary(c).Hex(), Surface: c.surface.Hex(), Text: c.text.Hex(),
		TextStrong: strong.Hex(), Field: scale(c.primary, 0.85).Hex(), Muted: muted(c).Hex(),
	}, nil
}

// checkContrast applies the WCAG AA minimums the four custom colors must meet.
func checkContrast(c pickedColors, strong RGB) *FieldError {
	switch {
	case ContrastRatio(c.text, c.surface) < 4.5:
		return &FieldError{Field: "text_color", Message: MsgContrastTextBg}
	case ContrastRatio(RGB{255, 255, 255}, c.primary) < 4.5:
		return &FieldError{Field: "primary_color", Message: MsgContrastTextPrim}
	case ContrastRatio(c.accent, c.surface) < 3.0:
		return &FieldError{Field: "accent_color", Message: MsgContrastAccentBg}
	case ContrastRatio(strong, c.accent) < 4.5:
		return &FieldError{Field: "accent_color", Message: MsgContrastTextAccnt}
	}

	return nil
}

// muted lightens the text by 35% while it still reads on the surface.
func muted(c pickedColors) RGB {
	if candidate := towardsWhite(c.text, 0.35); ContrastRatio(candidate, c.surface) >= 4.5 {
		return candidate
	}

	return c.text
}

// accentOnPrimary lightens the accent in ten steps until it reads on the primary.
func accentOnPrimary(c pickedColors) RGB {
	if ContrastRatio(c.accent, c.primary) >= 4.5 {
		return c.accent
	}

	for step := 1; step <= 10; step++ {
		if candidate := towardsWhite(c.accent, float64(step)*0.1); ContrastRatio(candidate, c.primary) >= 4.5 {
			return candidate
		}
	}

	return c.accent
}
