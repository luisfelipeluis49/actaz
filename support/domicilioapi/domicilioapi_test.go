package domicilioapi

import (
	"fmt"
	"strings"
	"testing"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
)

func sampleListedJSON() map[string]any {
	return map[string]any{
		"numeroComunicacao": "0800854512021820512320220001", "numeroProcesso": "00012345620268260100",
		"documentoDestinatario": "11222333000181", "nomeDestinatario": "Empresa X",
		"tribunalOrigem": "Tribunal de Justiça do Estado de São Paulo", "varaJudicial": "1ª Vara Cível",
		"autoresReclamantes": []any{map[string]any{"nome": "Fulano de Tal", "documento": "52998224725"}},
		"reus":               []any{map[string]any{"nome": "Empresa X"}}, "magistrado": "Juiz Y", "valorCausa": "100000.00",
		"tipoComunicacao": "CITACAO", "dataComunicacao": "2027-03-08T00:00:00Z", "dataFinalCiencia": "11-03-2027",
		"prazo": float64(15), "tipoPrazo": "DIAS", "segredoJustica": false, "status": "EM_CURSO",
		"linksDocumentos":           []any{"https://tribunal.example/teor/abc"},
		"linksDocumentosAdicionais": []any{"https://tribunal.example/anexo/def"},
		"ehComunicacaoPessoal":      true,
	}
}

func TestTheOpenPathKeepsOnlySafeCharacters(t *testing.T) {
	t.Parallel()
	got := OpenPath("0001234-56.2026.8.26.0100", "abc/../x")
	want := "/api/v1/processos/0001234-5620268260100/comunicacoes/abcx"
	if got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
}

func TestTheTenantIsTheProfileOfTheCompanysCNPJ(t *testing.T) {
	t.Parallel()
	body := map[string]any{
		"perfis": []any{
			map[string]any{"documento": "99.999.999/0001-91", "tenantId": "other"},
			map[string]any{"documento": "11222333000181", "tenantId": "3fa85f64-5717-4562-b3fc-2c963f66afa6"},
		},
	}
	tenant, ok := TenantFrom(body, "11222333000181")
	if !ok || tenant != "3fa85f64-5717-4562-b3fc-2c963f66afa6" {
		t.Fatalf("tenant = %q, ok = %v", tenant, ok)
	}
	if _, ok := TenantFrom(body, "00000000000000"); ok {
		t.Fatal("unknown CNPJ should not resolve a tenant")
	}
}

func TestKeepsMetadataAndDropsLinksAndParties(t *testing.T) {
	t.Parallel()
	item, ok := ParseItem(sampleListedJSON())
	if !ok {
		t.Fatal("expected sample item to parse")
	}
	if item.SourceID != "0800854512021820512320220001" || item.CommunicationType != models.DomicilioTypeCitation ||
		item.Sent.Literal != (date.Date{Year: 2027, Month: time.March, Day: 8}) ||
		item.CienciaDueOn == nil || *item.CienciaDueOn != (date.Date{Year: 2027, Month: time.March, Day: 11}) ||
		item.TermLength == nil || *item.TermLength != 15 || item.TermUnit == nil || *item.TermUnit != "DIAS" {
		t.Fatalf("unexpected parsed metadata: %+v", item)
	}
	dbg := fmt.Sprintf("%+v", item)
	for _, dropped := range []string{"tribunal.example", "Fulano", "52998224725", "Juiz Y", "100000"} {
		if strings.Contains(dbg, dropped) {
			t.Fatalf("%q leaked into parsed item: %s", dropped, dbg)
		}
	}
}

func TestAUTCMidnightIsReadOnTheEarlierDate(t *testing.T) {
	t.Parallel()
	item, ok := ParseItem(sampleListedJSON())
	if !ok {
		t.Fatal("parse failed")
	}
	if got := item.Sent.DateIn("America/Sao_Paulo"); got != (date.Date{Year: 2027, Month: time.March, Day: 7}) {
		t.Fatalf("UTC midnight date = %v, want 2027-03-07", got)
	}
	plain, _ := ParsePortalInstant("2027-03-08")
	afternoon, _ := ParsePortalInstant("2027-03-08T15:00:00Z")
	want := date.Date{Year: 2027, Month: time.March, Day: 8}
	if plain.DateIn("America/Sao_Paulo") != want || afternoon.DateIn("America/Sao_Paulo") != want {
		t.Fatalf("plain=%v afternoon=%v, want %v", plain.DateIn("America/Sao_Paulo"), afternoon.DateIn("America/Sao_Paulo"), want)
	}
}

func TestSealedFlagsAndUnknownTypes(t *testing.T) {
	t.Parallel()
	raw := sampleListedJSON()
	raw["segredoJustica"] = false
	raw["nivelSigilo"] = "1 - Segredo"
	raw["tipoComunicacao"] = "OUTRO"
	parsed, ok := ParseItem(raw)
	if !ok || !parsed.SealedAtSource || parsed.CommunicationType != models.DomicilioTypeIntimation {
		t.Fatalf("unexpected parsed item: ok=%v %+v", ok, parsed)
	}
	raw["numeroComunicacao"] = ""
	if _, ok := ParseItem(raw); ok {
		t.Fatal("missing numeroComunicacao must return false")
	}
}
