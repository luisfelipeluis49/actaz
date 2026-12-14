// Package tribunals maps a court's CNJ J.TR code (Res. CNJ 65/2008) to the
// tribunal acronym DJEN uses (siglaTribunal, and sigla in
// GET /api/v1/comunicacao/tribunal).
package tribunals

import (
	"fmt"

	"github.com/luisfelipeluis49/actaz/support/courtref"
)

// states lists Brazil's UFs in the order Res. CNJ 65/2008 numbers them (TR = pos + 1).
var states = [27]string{
	"AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI", "RJ",
	"RN", "RS", "RO", "RR", "SC", "SE", "SP", "TO",
}

var superiorAcronyms = map[[2]uint8]string{
	{3, 0}: "STJ",
	{5, 0}: "TST",
	{6, 0}: "TSE",
	{7, 0}: "STM",
}

// DJENAcronym returns the DJEN acronym for court when it is one DJEN lists.
func DJENAcronym(court courtref.Ref) (string, bool) {
	if court.Segment == 0 && court.Tribunal == 0 {
		return "", false
	}
	if name, ok := superiorAcronyms[[2]uint8{court.Segment, court.Tribunal}]; ok {
		return name, true
	}

	return regionalAcronym(court.Segment, court.Tribunal)
}

func regionalAcronym(segment, tribunal uint8) (string, bool) {
	switch {
	case segment == 4 && tribunal >= 1 && tribunal <= 6:
		return fmt.Sprintf("TRF%d", tribunal), true
	case segment == 5 && tribunal >= 1 && tribunal <= 24:
		return fmt.Sprintf("TRT%d", tribunal), true
	case segment == 6:
		return prefixedState("TRE-", tribunal)
	case segment == 8 && tribunal == 7:
		return "TJDFT", true
	case segment == 8:
		return prefixedState("TJ", tribunal)
	case segment == 9 && (tribunal == 13 || tribunal == 21 || tribunal == 26):
		return prefixedState("TJM", tribunal)
	default:
		return "", false
	}
}

func prefixedState(prefix string, tribunal uint8) (string, bool) {
	if tribunal < 1 || int(tribunal) > len(states) {
		return "", false
	}

	return prefix + states[tribunal-1], true
}
