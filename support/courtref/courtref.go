// Package courtref identifies a court by the segments J.TR of the CNJ unique
// number (Res. CNJ 65/2008), such as 8.26 (TJSP) or 4.03 (TRF3).
package courtref

import (
	"fmt"
	"strconv"
	"strings"
)

// CNJ segments (J) the holiday rules distinguish.
const (
	segmentSTF     = 1
	segmentSTJ     = 3
	segmentFederal = 4
	maxUnitLength  = 20
)

// Ref is a court. Segment and Tribunal are zero for an unknown court; Unit is the
// optional court unit (comarca, foro, vara) of the per-court calendar (#25), as
// in 8.26/0100.
type Ref struct {
	Segment  uint8
	Tribunal uint8
	known    bool
	Unit     string
}

// Parse reads J.TR (8.26), J.TR/unit (8.26/0100) or a full CNJ number
// (NNNNNNN-DD.AAAA.J.TR.OOOO).
func Parse(input string) (Ref, bool) {
	court, unit, hasUnit := strings.Cut(strings.TrimSpace(input), "/")
	if hasUnit && !validUnit(unit) {
		return Ref{}, false
	}
	parts := strings.Split(court, ".")
	segment, tribunal, ok := segments(parts)
	if !ok || (hasUnit && len(parts) != 2) {
		return Ref{}, false
	}

	return Ref{Segment: segment, Tribunal: tribunal, known: true, Unit: unit}, true
}

func validUnit(unit string) bool {
	if unit == "" || len(unit) > maxUnitLength {
		return false
	}
	for _, c := range unit {
		if (c < '0' || c > '9') && (c < 'a' || c > 'z') && (c < 'A' || c > 'Z') && c != '-' {
			return false
		}
	}

	return true
}

// segments reads J and TR from the two forms: J.TR or a masked CNJ number.
func segments(parts []string) (uint8, uint8, bool) {
	var segment, tribunal string
	switch len(parts) {
	case 2:
		segment, tribunal = parts[0], parts[1]
	case 5:
		segment, tribunal = parts[2], parts[3]
	default:
		return 0, 0, false
	}
	j, errJ := strconv.ParseUint(segment, 10, 8)
	tr, errTR := strconv.ParseUint(tribunal, 10, 8)
	if len(segment) != 1 || len(tribunal) != 2 || errJ != nil || errTR != nil || j < 1 || j > 9 {
		return 0, 0, false
	}

	return uint8(j), uint8(tr), true
}

// Code is J.TR, or J.TR/unit; false for an unknown court.
func (r Ref) Code() (string, bool) {
	if !r.known {
		return "", false
	}
	code := fmt.Sprintf("%d.%02d", r.Segment, r.Tribunal)
	if r.Unit != "" {
		code += "/" + r.Unit
	}

	return code, true
}

// IsFederalJustice is segment J = 4 (Justiça Federal).
func (r Ref) IsFederalJustice() bool { return r.known && r.Segment == segmentFederal }

// ObservesFederalJusticeHolidays reports whether the Lei 5.010/1966 art. 62
// holidays apply: the Justiça Federal (J = 4), the STJ (J = 3), the TST, TSE and
// STM (J = 5, 6, 7 with TR = 00) and the STF (J = 1). The regional labour,
// electoral and military courts are not "Tribunais Superiores".
// TODO(legal): whether art. 62 also binds the regional labour courts
// (court-calendar.md L2).
func (r Ref) ObservesFederalJusticeHolidays() bool {
	if !r.known {
		return false
	}
	switch r.Segment {
	case segmentFederal, segmentSTJ, segmentSTF:
		return true
	default:
		return r.Tribunal == 0 && r.Segment >= 5 && r.Segment <= 7
	}
}

// IsHigherCourt is the STF or one of the "Tribunais Superiores" of art. 62
// (STJ, TST, TSE, STM).
func (r Ref) IsHigherCourt() bool { return r.ObservesFederalJusticeHolidays() && !r.IsFederalJustice() }
