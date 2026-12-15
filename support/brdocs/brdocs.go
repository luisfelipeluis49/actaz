// Package brdocs validates and formats Brazilian CPF and CNPJ numbers using the
// Receita Federal modulo-11 check digits (#82).
package brdocs

import "strings"

// ParseCPF returns the 11 digits of a valid CPF (masked or bare), or false.
func ParseCPF(input string) (string, bool) {
	digits, ok := onlyDigits(input, ".- ")
	if !ok || len(digits) != 11 || isRepeated(digits) {
		return "", false
	}
	d1 := cpfDigit(digits[:9])
	d2 := cpfDigit(digits[:10])
	if int(digits[9]-'0') != d1 || int(digits[10]-'0') != d2 {
		return "", false
	}

	return digits, true
}

// ParseCNPJ returns the 14 digits of a valid CNPJ (masked or bare), or false.
func ParseCNPJ(input string) (string, bool) {
	digits, ok := onlyDigits(input, ".-/ ")
	if !ok || len(digits) != 14 || isRepeated(digits) {
		return "", false
	}
	d1 := cnpjDigit(digits[:12], []int{5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2})
	d2 := cnpjDigit(digits[:13], []int{6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2})
	if int(digits[12]-'0') != d1 || int(digits[13]-'0') != d2 {
		return "", false
	}

	return digits, true
}

// FormatCNPJ formats 14 digits as 00.000.000/0000-00.
func FormatCNPJ(digits string) string {
	if len(digits) != 14 {
		return digits
	}

	return digits[:2] + "." + digits[2:5] + "." + digits[5:8] + "/" + digits[8:12] + "-" + digits[12:]
}

// MaskCPF renders a CPF showing only its last two digits (***.***.***-12).
func MaskCPF(hint string) string { return "***.***.***-" + hint }

func onlyDigits(input, separators string) (string, bool) {
	trimmed := strings.TrimSpace(input)
	var b strings.Builder
	for _, r := range trimmed {
		if r >= '0' && r <= '9' {
			b.WriteRune(r)
			continue
		}
		if !strings.ContainsRune(separators, r) {
			return "", false
		}
	}

	return b.String(), true
}

func isRepeated(digits string) bool {
	for i := 1; i < len(digits); i++ {
		if digits[i] != digits[0] {
			return false
		}
	}

	return true
}

func cpfDigit(prefix string) int {
	weightStart := len(prefix) + 1
	sum := 0
	for i := 0; i < len(prefix); i++ {
		sum += int(prefix[i]-'0') * (weightStart - i)
	}
	rest := (sum * 10) % 11
	if rest == 10 {
		return 0
	}

	return rest
}

func cnpjDigit(prefix string, weights []int) int {
	sum := 0
	for i, w := range weights {
		sum += int(prefix[i]-'0') * w
	}
	rest := sum % 11
	if rest < 2 {
		return 0
	}

	return 11 - rest
}
