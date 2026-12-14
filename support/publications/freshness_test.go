package publications

import (
	"testing"
	"time"

	"go.laravel.com/date"
)

var sampleTribunalList = []byte(`[
	{ "uf": "", "nomeEstado": "Nacional", "instituicoes": [
		{ "sigla": "CNJ", "nome": "Conselho Nacional de Justiça", "dataUltimoEnvio": "08/07/2020" },
		{ "sigla": "CJF", "nome": "Conselho da Justiça Federal", "dataUltimoEnvio": "03/12/2026", "active": true }
	]},
	{ "uf": "AC", "nomeEstado": "Acre", "instituicoes": [
		{ "sigla": "TRF1", "nome": "TRF 1ª Região", "dataUltimoEnvio": "02/12/2026" }
	]},
	{ "uf": "AM", "nomeEstado": "Amazonas", "instituicoes": [
		{ "sigla": "TRF1", "nome": "TRF 1ª Região", "dataUltimoEnvio": "03/12/2026" },
		{ "sigla": "TJAM", "nome": "TJ do Amazonas", "dataUltimoEnvio": "invalida" },
		{ "nome": "Sem sigla", "dataUltimoEnvio": "03/12/2026" }
	]}
]`)

func TestParsesTheTribunalListAndDedupesTribunalsListedInSeveralStates(t *testing.T) {
	statuses, err := ParseStatuses(sampleTribunalList)
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"CJF", "CNJ", "TJAM", "TRF1"}
	if len(statuses) != len(want) {
		t.Fatalf("got %d statuses, want %d", len(statuses), len(want))
	}
	for i, w := range want {
		if statuses[i].Acronym != w {
			t.Fatalf("statuses[%d].Acronym = %q, want %q", i, statuses[i].Acronym, w)
		}
	}
	if statuses[1].State != nil || *statuses[1].LastSentOn != (date.Date{Year: 2020, Month: time.July, Day: 8}) ||
		statuses[2].LastSentOn != nil || *statuses[3].LastSentOn != (date.Date{Year: 2026, Month: time.December, Day: 3}) {
		t.Errorf("statuses = %+v", statuses)
	}
}

func TestParsesBrazilianDatesOnly(t *testing.T) {
	got := parseBRDate("03/12/2026")
	if got == nil || *got != (date.Date{Year: 2026, Month: time.December, Day: 3}) {
		t.Fatalf("valid date = %v", got)
	}
	if parseBRDate("2026-12-03") != nil || parseBRDate("31/02/2026") != nil {
		t.Fatal("invalid dates must return nil")
	}
}
