// Package brdocuments validates and formats Brazilian CPF and CNPJ numbers
// (Receita Federal modulo-11 check digits), rejecting repeated-digit sequences.
package brdocuments

import "strings"

// ParseCPF returns the 11 bare digits of a valid CPF, masked or unmasked.
func ParseCPF(input string) (string, bool) {
	digits, ok := onlyDigits(input, ".- ")
	if !ok || len(digits) != 11 || isRepeated(digits) {
		return "", false
	}

	return digits, checkCPF(digits)
}

// ParseCNPJ returns the 14 bare digits of a valid CNPJ, masked or unmasked.
func ParseCNPJ(input string) (string, bool) {
	digits, ok := onlyDigits(input, ".-/ ")
	if !ok || len(digits) != 14 || isRepeated(digits) {
		return "", false
	}

	return digits, checkCNPJ(digits)
}

// ParseCPFOrCNPJ returns the bare digits of a valid CPF or CNPJ.
func ParseCPFOrCNPJ(input string) (string, bool) {
	if digits, ok := ParseCPF(input); ok {
		return digits, true
	}

	return ParseCNPJ(input)
}

// FormatCNPJ formats 14 digits as 00.000.000/0000-00.
func FormatCNPJ(digits string) string {
	if len(digits) != 14 {
		return digits
	}

	return digits[:2] + "." + digits[2:5] + "." + digits[5:8] + "/" + digits[8:12] + "-" + digits[12:]
}

// MaskCPF masks a CPF showing only its last two-digit hint.
func MaskCPF(hint string) string {
	return "***.***.***-" + hint
}

func onlyDigits(input, separators string) (string, bool) {
	trimmed := strings.TrimSpace(input)
	var out strings.Builder
	for _, r := range trimmed {
		switch {
		case r >= '0' && r <= '9':
			out.WriteRune(r)
		case !strings.ContainsRune(separators, r):
			return "", false
		}
	}

	return out.String(), true
}

func isRepeated(digits string) bool {
	for i := 1; i < len(digits); i++ {
		if digits[i] != digits[0] {
			return false
		}
	}

	return len(digits) > 0
}

func checkCPF(digits string) bool {
	return cpfDigit(digits[:9]) == int(digits[9]-'0') && cpfDigit(digits[:10]) == int(digits[10]-'0')
}

func cpfDigit(prefix string) int {
	sum, weight := 0, len(prefix)+1
	for i := range len(prefix) {
		sum += int(prefix[i]-'0') * (weight - i)
	}
	rest := (sum * 10) % 11
	if rest == 10 {
		return 0
	}

	return rest
}

func checkCNPJ(digits string) bool {
	w1 := []int{5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2}
	w2 := []int{6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2}

	return cnpjDigit(digits[:12], w1) == int(digits[12]-'0') && cnpjDigit(digits[:13], w2) == int(digits[13]-'0')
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
