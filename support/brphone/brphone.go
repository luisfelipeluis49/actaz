// Package brphone normalizes Brazilian landline and mobile numbers.
package brphone

import "strings"

// ddds are the geographic area codes of Anatel's Plano Geral de Códigos Nacionais.
var ddds = map[string]bool{}

func init() {
	for _, ddd := range strings.Fields("11 12 13 14 15 16 17 18 19 21 22 24 27 28 31 32 33 34 35 37 38 41 42 43 44 45 46 47 48 " +
		"49 51 53 54 55 61 62 63 64 65 66 67 68 69 71 73 74 75 77 79 81 82 83 84 85 86 87 88 89 91 92 93 94 95 96 97 98 99") {
		ddds[ddd] = true
	}
}

// Normalize accepts domestic or country-code-prefixed numbers and returns
// "+55" plus the national number, or "" when the input is not a valid number.
func Normalize(input string) string {
	input = strings.TrimSpace(input)
	international := strings.HasPrefix(input, "+")
	input = strings.TrimPrefix(input, "+")

	digits, ok := digitsOnly(input)
	if !ok {
		return ""
	}

	national, ok := nationalPart(digits, international)
	if !ok || !validNational(national) {
		return ""
	}

	return "+55" + national
}

// nationalPart drops the country code of an international number (or of any
// number too long to be domestic), which must then be Brazil's 55.
func nationalPart(digits string, international bool) (string, bool) {
	if !international && len(digits) <= 11 {
		return digits, true
	}

	national := strings.TrimPrefix(digits, "55")

	return national, national != digits
}

// digitsOnly strips the separators a person types; any other byte fails.
func digitsOnly(input string) (string, bool) {
	var digits strings.Builder
	for _, char := range []byte(input) {
		switch {
		case char >= '0' && char <= '9':
			digits.WriteByte(char)
		case char == ' ' || char == '(' || char == ')' || char == '-':
		default:
			return "", false
		}
	}

	return digits.String(), true
}

// validNational checks the area code and the 8-digit landline or 9-digit mobile shape.
func validNational(national string) bool {
	if len(national) < 10 || !ddds[national[:2]] {
		return false
	}

	rest := national[2:]
	if len(rest) == 8 {
		return rest[0] >= '2' && rest[0] <= '5'
	}

	return len(rest) == 9 && rest[0] == '9'
}
