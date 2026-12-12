package publications_test

import (
	"testing"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/support/publications"
)

// djenItem is an anonymised item in the shape recorded from the live API on
// 2026-12-03 (all values synthetic).
func djenItem(t *testing.T) map[string]any {
	t.Helper()

	items, err := publications.DecodeItems([]byte(`{"items":[{
		"id": 900000001, "data_disponibilizacao": "2026-12-01", "siglaTribunal": "TJSP", "tipoComunicacao": "Intimação",
		"nomeOrgao": "1ª Vara Cível de Exemplo", "idOrgao": 100001, "texto": "<p>Intimação de teste.</p>",
		"numero_processo": "10001233520248260100", "meio": "D", "link": "https://example.invalid/processo",
		"tipoDocumento": "Despacho", "nomeClasse": "PROCEDIMENTO COMUM CÍVEL", "ativo": true, "hash": "hashExemplo0001",
		"status": "P", "motivo_cancelamento": null, "data_cancelamento": null, "datadisponibilizacao": "01/12/2026",
		"numeroprocessocommascara": "1000123-35.2024.8.26.0100",
		"destinatarios": [{"comunicacao_id": 900000001, "nome": "PARTE EXEMPLO A", "polo": "A"}],
		"destinatarioadvogados": [{"id": 1, "created_at": "2026-11-27T10:00:00", "updated_at": "2026-11-27T10:00:00",
			"advogado": {"id": 1, "nome": "ADVOGADA EXEMPLO UM", "numero_oab": "0999001", "uf_oab": "sp"}}]
	}]}`))
	if err != nil {
		t.Fatal(err)
	}

	return items[0]
}

func parsed(t *testing.T, item map[string]any) publications.Raw {
	t.Helper()

	raw, ok := publications.ParseItem(item)
	if !ok {
		t.Fatal("the item must parse")
	}

	return raw
}

func TestParsesTheDocumentedFields(t *testing.T) {
	t.Parallel()
	raw := parsed(t, djenItem(t))

	if raw.SourceID != "900000001" || raw.Tribunal != "TJSP" || raw.AvailabilityDate != (date.Date{Year: 2026, Month: 12, Day: 1}) {
		t.Fatalf("identity = %+v", raw)
	}
	if *raw.CaseNumber != "1000123-35.2024.8.26.0100" || *raw.CourtUnitSourceID != "100001" || raw.IsCancelled() {
		t.Errorf("case/unit/cancelled = %+v", raw)
	}
	if raw.Lawyers[0].Number != "999001" || raw.Lawyers[0].State != "SP" {
		t.Errorf("lawyer = %+v", raw.Lawyers[0])
	}
}

func TestItFallsBackToTheBrazilianDateField(t *testing.T) {
	t.Parallel()
	item := djenItem(t)
	item["data_disponibilizacao"] = nil

	if got := parsed(t, item).AvailabilityDate; got != (date.Date{Year: 2026, Month: 12, Day: 1}) {
		t.Fatalf("date = %s", got)
	}
}

func TestItDetectsCancellation(t *testing.T) {
	t.Parallel()
	item := djenItem(t)
	item["ativo"], item["data_cancelamento"], item["motivo_cancelamento"] = false, "2026-12-02T09:00:00", "Publicado por engano"
	raw := parsed(t, item)

	if !raw.IsCancelled() || raw.CancelledOn == nil || *raw.CancelledOn != (date.Date{Year: 2026, Month: 12, Day: 2}) {
		t.Fatalf("cancellation = %+v", raw)
	}
}

func TestBookkeepingFieldsDoNotChangeTheContentHash(t *testing.T) {
	t.Parallel()
	base := parsed(t, djenItem(t)).ContentSHA256

	touched := djenItem(t)
	touched["destinatarioadvogados"].([]any)[0].(map[string]any)["updated_at"] = "2026-12-02T08:00:00"
	edited := djenItem(t)
	edited["texto"] = "<p>Outro texto.</p>"

	if parsed(t, touched).ContentSHA256 != base {
		t.Error("a bookkeeping field must not change the hash")
	}
	if parsed(t, edited).ContentSHA256 == base {
		t.Error("a content change must change the hash")
	}
}

func TestItSkipsItemsWithoutIDOrDate(t *testing.T) {
	t.Parallel()
	noID := djenItem(t)
	noID["id"] = nil
	noDate := djenItem(t)
	noDate["data_disponibilizacao"], noDate["datadisponibilizacao"] = nil, nil

	for _, item := range []map[string]any{noID, noDate} {
		if _, ok := publications.ParseItem(item); ok {
			t.Errorf("%v must be skipped", item["id"])
		}
	}
}

func TestItMasksNumbersWhoseCheckDigitsFail(t *testing.T) {
	t.Parallel()
	item := djenItem(t)
	item["numero_processo"] = "10001233620248260100"

	if got := *parsed(t, item).CaseNumber; got != "1000123-36.2024.8.26.0100" {
		t.Fatalf("case number = %s", got)
	}
}
