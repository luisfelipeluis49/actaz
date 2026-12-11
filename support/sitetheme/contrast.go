package sitetheme

import (
	"math"
	"strconv"
	"strings"
)

// RGB is an sRGB color.
type RGB struct{ R, G, B uint8 }

// NormalizeHex accepts only "#rrggbb" (any case, surrounding spaces) and
// returns it lowercase; anything else, including CSS injection, is "".
func NormalizeHex(input string) string {
	hex, found := strings.CutPrefix(strings.TrimSpace(input), "#")
	if !found || len(hex) != 6 {
		return ""
	}

	if _, err := strconv.ParseUint(hex, 16, 32); err != nil || strings.ContainsAny(hex, "+-_") {
		return ""
	}

	return "#" + strings.ToLower(hex)
}

// ParseHex returns the channels of a valid "#rrggbb" color.
func ParseHex(input string) (RGB, bool) {
	hex := NormalizeHex(input)
	if hex == "" {
		return RGB{}, false
	}

	value, _ := strconv.ParseUint(hex[1:], 16, 32)

	return RGB{uint8(value >> 16), uint8(value >> 8), uint8(value)}, true
}

// Hex formats the color as "#rrggbb".
func (c RGB) Hex() string {
	const digits = "0123456789abcdef"

	return "#" + string([]byte{
		digits[c.R>>4], digits[c.R&15], digits[c.G>>4], digits[c.G&15], digits[c.B>>4], digits[c.B&15],
	})
}

func channel(value uint8) float64 {
	c := float64(value) / 255

	if c <= 0.04045 {
		return c / 12.92
	}

	return math.Pow((c+0.055)/1.055, 2.4)
}

// Luminance is the WCAG 2.1 relative luminance.
func Luminance(c RGB) float64 {
	return 0.2126*channel(c.R) + 0.7152*channel(c.G) + 0.0722*channel(c.B)
}

// ContrastRatio is the WCAG 2.1 contrast ratio of two colors, always >= 1.
func ContrastRatio(a, b RGB) float64 {
	lighter, darker := Luminance(a), Luminance(b)
	if lighter < darker {
		lighter, darker = darker, lighter
	}

	return (lighter + 0.05) / (darker + 0.05)
}

func scale(c RGB, factor float64) RGB {
	apply := func(v uint8) uint8 { return uint8(math.Round(math.Min(255, math.Max(0, float64(v)*factor)))) }

	return RGB{apply(c.R), apply(c.G), apply(c.B)}
}

func towardsWhite(c RGB, amount float64) RGB {
	mix := func(v uint8) uint8 {
		return uint8(math.Round(math.Min(255, math.Max(0, float64(v)+(255-float64(v))*amount))))
	}

	return RGB{mix(c.R), mix(c.G), mix(c.B)}
}
