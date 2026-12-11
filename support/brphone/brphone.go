// Package brphone normalizes Brazilian phone numbers so two spellings of one
// number match (contact deduplication, WhatsApp threads).
package brphone

import (
	"slices"
	"strings"
)

// geographicDDDs are the 67 area codes of Anatel's Plano Geral de Códigos
// Nacionais.
var geographicDDDs = []int{
	11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 22, 24, 27, 28, 31, 32, 33, 34, 35, 37, 38, 41, 42, 43, 44, 45, 46, 47, 48,
	49, 51, 53, 54, 55, 61, 62, 63, 64, 65, 66, 67, 68, 69, 71, 73, 74, 75, 77, 79, 81, 82, 83, 84, 85, 86, 87, 88, 89,
	91, 92, 93, 94, 95, 96, 97, 98, 99,
}

// Normalize returns +55<ddd><number> for a domestic or country-code prefixed
// landline or mobile number, and false for anything else.
func Normalize(input string) (string, bool) {
	input = strings.TrimSpace(input)
	digits, ok := digitsOf(strings.TrimPrefix(input, "+"))
	if !ok {
		return "", false
	}

	national, ok := nationalPart(digits, strings.HasPrefix(input, "+"))
	if !ok || !validNational(national) {
		return "", false
	}

	return "+55" + national, true
}

// nationalPart drops the country code when the number carries one.
func nationalPart(digits string, international bool) (string, bool) {
	if !international && len(digits) <= 11 {
		return digits, true
	}

	return strings.CutPrefix(digits, "55")
}

// digitsOf keeps the digits of a string made only of digits, spaces, hyphens
// and parentheses.
func digitsOf(text string) (string, bool) {
	var digits strings.Builder
	for _, r := range text {
		switch {
		case r >= '0' && r <= '9':
			digits.WriteRune(r)
		case r == ' ' || r == '(' || r == ')' || r == '-':
		default:
			return "", false
		}
	}

	return digits.String(), true
}

// validNational checks the area code and the 8 digit (landline, starts 2 to
// 5) or 9 digit (mobile, starts 9) subscriber number.
func validNational(national string) bool {
	if len(national) < 2 {
		return false
	}

	ddd := int(national[0]-'0')*10 + int(national[1]-'0')
	number := national[2:]
	landline := len(number) == 8 && number[0] >= '2' && number[0] <= '5'
	mobile := len(number) == 9 && number[0] == '9'

	return slices.Contains(geographicDDDs, ddd) && (landline || mobile)
}
