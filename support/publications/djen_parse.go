package publications

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"sort"
	"strings"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/oab"
)

// DecodeItems reads a DJEN page's items[], keeping numbers exact (UseNumber) so
// the verbatim payload keeps its integer ids.
func DecodeItems(page []byte) ([]map[string]any, error) {
	var doc struct {
		Items []map[string]any `json:"items"`
	}
	decoder := json.NewDecoder(bytes.NewReader(page))
	decoder.UseNumber()
	if err := decoder.Decode(&doc); err != nil {
		return nil, err
	}

	return doc.Items, nil
}

// ParseItem normalises one items[] element. Items without an id, tribunal or
// availability date are skipped (ok false).
func ParseItem(item map[string]any) (Raw, bool) {
	id, tribunal := scalar(item, "id"), text(item, "siglaTribunal")
	availability, hasDate := availabilityDate(item)
	if id == nil || tribunal == nil || !hasDate {
		return Raw{}, false
	}
	raw := Raw{
		SourceID: *id, SourceHash: text(item, "hash"), SourceURL: text(item, "link"), Tribunal: *tribunal,
		CourtUnit: text(item, "nomeOrgao"), CourtUnitSourceID: scalar(item, "idOrgao"), CaseNumber: caseNumber(item),
		CommunicationType: text(item, "tipoComunicacao"), DocumentType: text(item, "tipoDocumento"),
		ProceduralClass: text(item, "nomeClasse"), Medium: text(item, "meio"), AvailabilityDate: availability,
		Active: isActive(item), CancellationReason: text(item, "motivo_cancelamento"),
		Lawyers: lawyersOf(item), ContentSHA256: contentSHA256(item), Payload: item,
	}
	raw.Text, _ = item["texto"].(string)
	raw.CancelledOn = cancelledOn(item)

	return raw, true
}

func cancelledOn(item map[string]any) *date.Date {
	if when := text(item, "data_cancelamento"); when != nil {
		return parseDate(*when)
	}

	return nil
}

// isActive is true unless the source says "ativo": false.
func isActive(item map[string]any) bool {
	active, isBool := item["ativo"].(bool)

	return !isBool || active
}

func lawyersOf(item map[string]any) []RecipientLawyer {
	var out []RecipientLawyer
	for _, entry := range list(item, "destinatarioadvogados") {
		lawyer, _ := entry["advogado"].(map[string]any)
		l := RecipientLawyer{Name: str(text(lawyer, "nome"))}
		if number := text(lawyer, "numero_oab"); number != nil {
			l.Number = oab.NormalizeNumber(*number)
		}
		if state := text(lawyer, "uf_oab"); state != nil {
			l.State = oab.NormalizeSection(*state)
		}
		out = append(out, l)
	}

	return out
}

// contentSHA256 hashes only what a reader would call the content, in a fixed
// order, serialised compactly with no HTML escaping, so hashes stay identical to
// the ones stored before the migration.
func contentSHA256(item map[string]any) string {
	canonical := []any{
		item["texto"], item["ativo"], item["status"], item["motivo_cancelamento"], item["data_cancelamento"],
		item["data_disponibilizacao"], item["numero_processo"], item["tipoComunicacao"], item["tipoDocumento"],
		item["nomeOrgao"], lawyerTuples(item), partyTuples(item),
	}
	var buf bytes.Buffer
	encoder := json.NewEncoder(&buf)
	encoder.SetEscapeHTML(false)
	_ = encoder.Encode(canonical) // plain values: cannot fail
	body := strings.NewReplacer(" ", "\\u2028", " ", "\\u2029").Replace(strings.TrimSuffix(buf.String(), "\n"))
	sum := sha256.Sum256([]byte(body))

	return hex.EncodeToString(sum[:])
}

func lawyerTuples(item map[string]any) [][]string {
	out := [][]string{}
	for _, entry := range list(item, "destinatarioadvogados") {
		lawyer, _ := entry["advogado"].(map[string]any)
		out = append(out, []string{str(text(lawyer, "numero_oab")), str(text(lawyer, "uf_oab")), str(text(lawyer, "nome"))})
	}

	return sortedTuples(out)
}

func partyTuples(item map[string]any) [][]string {
	out := [][]string{}
	for _, party := range list(item, "destinatarios") {
		out = append(out, []string{str(text(party, "nome")), str(text(party, "polo"))})
	}

	return sortedTuples(out)
}

func sortedTuples(rows [][]string) [][]string {
	sort.Slice(rows, func(i, j int) bool { return strings.Join(rows[i], "\x00") < strings.Join(rows[j], "\x00") })

	return rows
}

func availabilityDate(item map[string]any) (date.Date, bool) {
	if when := text(item, "data_disponibilizacao"); when != nil {
		if d := parseDate(*when); d != nil {
			return *d, true
		}
	}
	if when := text(item, "datadisponibilizacao"); when != nil {
		if t, err := time.Parse("02/01/2006", *when); err == nil {
			return date.Of(t), true
		}
	}

	return date.Date{}, false
}

// parseDate accepts yyyy-mm-dd, optionally followed by a time.
func parseDate(value string) *date.Date {
	value = strings.TrimSpace(value)
	if len(value) < 10 {
		return nil
	}
	t, err := time.Parse("2006-01-02", value[:10])
	if err != nil {
		return nil
	}
	d := date.Of(t)

	return &d
}

// caseNumber is the masked CNJ number. It falls back to masking the raw digits
// when the check digits do not validate, so a tribunal typo never drops a
// publication; matching then simply finds no case.
func caseNumber(item map[string]any) *string {
	raw := text(item, "numero_processo")
	if raw == nil {
		raw = text(item, "numeroprocessocommascara")
	}
	if raw == nil {
		return nil
	}
	digits := onlyDigits(*raw)
	if len(digits) != 20 {
		return nil
	}
	masked := fmt.Sprintf("%s-%s.%s.%s.%s.%s", digits[0:7], digits[7:9], digits[9:13], digits[13:14], digits[14:16], digits[16:20])
	if number, err := cnj.Parse(digits); err == nil {
		masked = number.String()
	}

	return &masked
}

func list(m map[string]any, key string) []map[string]any {
	var out []map[string]any
	items, _ := m[key].([]any)
	for _, entry := range items {
		if entry, ok := entry.(map[string]any); ok {
			out = append(out, entry)
		}
	}

	return out
}

func text(m map[string]any, key string) *string {
	s, ok := m[key].(string)
	if s = strings.TrimSpace(s); !ok || s == "" {
		return nil
	}

	return &s
}

func scalar(m map[string]any, key string) *string {
	if n, ok := m[key].(json.Number); ok {
		s := n.String()

		return &s
	}

	return text(m, key)
}

func str(s *string) string {
	if s == nil {
		return ""
	}

	return *s
}
