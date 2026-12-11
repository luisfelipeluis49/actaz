// Package calculators holds the legal calculators (#69, ADR 0070): pure
// functions with no I/O and no persisted client data. Money is int64 cents and
// a rate is a Ratio in parts per million, so no float reaches a monetary value.
// Intermediate products are 128-bit (math/big) and checked: an overflow comes
// back as an input error and never wraps. Rounding is half-up (x.5 goes away
// from zero), once per stored value.
package calculators

import (
	"math"
	"math/big"
	"strconv"
	"strings"
)

// PPM is one whole unit in parts per million.
const PPM int64 = 1_000_000

// FactorScale is the scale of intermediate powers such as (1 + i)^n.
const FactorScale int64 = 1_000_000_000_000

// ppmPerPercent: one percent is 10 000 ppm, so each of four decimals is 1 ppm.
const ppmPerPercent int64 = 10_000

// maxPercentDecimals is how many decimals a pt-BR percentage may carry.
const maxPercentDecimals = 4

// Ratio is a rate or share in parts per million; 1_000_000 is 100%.
type Ratio int64

// ParsePercent reads a pt-BR percentage ("1,5" is 15 000 ppm) with at most four
// decimals. Only digits and one comma are accepted, with an optional trailing
// "%". Signs, dots, empty input and a fifth decimal return false so the caller
// reports one clear format error.
func ParsePercent(text string) (Ratio, bool) {
	text = strings.TrimSpace(text)
	text = strings.TrimSpace(strings.TrimSuffix(text, "%"))
	whole, frac, _ := strings.Cut(text, ",")
	if !allDigits(whole) || whole == "" || len(frac) > maxPercentDecimals || !allDigits(frac) {
		return 0, false
	}
	units, err := strconv.ParseInt(whole, 10, 64)
	if err != nil || units > (math.MaxInt64-int64(PPM))/ppmPerPercent {
		return 0, false
	}
	decimals := int64(0)
	if frac != "" {
		decimals, _ = strconv.ParseInt(frac+strings.Repeat("0", maxPercentDecimals-len(frac)), 10, 64)
	}

	return Ratio(units*ppmPerPercent + decimals), true
}

func allDigits(s string) bool {
	for _, c := range s {
		if c < '0' || c > '9' {
			return false
		}
	}

	return true
}

// i128 limits: results outside the signed 128-bit range count as overflow, as
// in the Rust oracle.
const int128Bits = 127

// wide is a 128-bit checked integer; a nil *big.Int means "overflowed".
type wide = *big.Int

func fits(v *big.Int) wide {
	if v == nil || v.BitLen() > int128Bits {
		return nil
	}

	return v
}

func w(v int64) wide { return big.NewInt(v) }

func mul(a, b wide) wide {
	if a == nil || b == nil {
		return nil
	}

	return fits(new(big.Int).Mul(a, b))
}

func add(a, b wide) wide {
	if a == nil || b == nil {
		return nil
	}

	return fits(new(big.Int).Add(a, b))
}

// DivRound is round_half_up(numerator / denominator) for a non-negative
// numerator and a positive denominator, as floor((2n + d) / 2d). ok is false on
// overflow or invalid operands.
func divRound(numerator, denominator wide) wide {
	if numerator == nil || denominator == nil || numerator.Sign() < 0 || denominator.Sign() <= 0 {
		return nil
	}
	doubled := add(mul(numerator, w(2)), denominator)
	twice := mul(denominator, w(2))
	if doubled == nil || twice == nil {
		return nil
	}

	return new(big.Int).Quo(doubled, twice)
}

// DivRound is divRound on int64 operands, for tests and callers outside the package.
func DivRound(numerator, denominator int64) (int64, bool) {
	return toInt64(divRound(w(numerator), w(denominator)))
}

func toInt64(v wide) (int64, bool) {
	if v == nil || !v.IsInt64() {
		return 0, false
	}

	return v.Int64(), true
}

// PortionCents is cents × ppm / 1 000 000, rounded half-up: a share of an
// amount or an index multiplier.
func PortionCents(cents int64, ppm int64) (int64, bool) {
	return toInt64(divRound(mul(w(cents), w(ppm)), w(PPM)))
}

// GrowthFactor is (1 + ratio)^exp as fixed point in FactorScale units, rounding
// half-up at each multiplication. ok is false when the result overflows 128
// bits, which the user sees as an out-of-range input.
func GrowthFactor(ratio Ratio, exp uint32) (*big.Int, bool) {
	f := growth(ratio, exp)

	return f, f != nil
}

func growth(ratio Ratio, exp uint32) wide {
	base := add(w(FactorScale), mul(w(int64(ratio)), w(FactorScale/PPM)))
	acc := w(FactorScale)
	for range exp {
		acc = divRound(mul(acc, base), w(FactorScale))
		if acc == nil {
			return nil
		}
	}

	return acc
}
