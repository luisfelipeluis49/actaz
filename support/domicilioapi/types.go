// Package domicilioapi holds the CNJ Domicílio Judicial Eletrônico client,
// whitelist parser, and test fake without application service dependencies (#82).
package domicilioapi

import (
	"context"
	"fmt"
	"strings"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// MaxWindowDays is the widest range the portal accepts in one listing query.
const MaxWindowDays = 7

// APIAuth holds decrypted credentials for a single request. Never logged.
type APIAuth struct {
	ClientID     string
	ClientSecret string
	OnBehalfOf   string
	TenantID     *string
	CNPJ         string
}

// String redacts credentials if formatted.
func (APIAuth) String() string { return "APIAuth([redacted])" }

// ListQuery is an inclusive window of at most MaxWindowDays days.
type ListQuery struct {
	From date.Date
	To   date.Date
}

// PortalInstant keeps a portal timestamp alongside its literal date component.
type PortalInstant struct {
	Literal date.Date
	Instant *time.Time
}

// DateIn returns the earlier of the literal date and the instant converted into timeZone.
func (p PortalInstant) DateIn(timeZone string) date.Date {
	if p.Instant == nil {
		return p.Literal
	}
	loc, err := time.LoadLocation(timeZone)
	if err != nil {
		loc = zone.Location
	}
	local := date.Of(p.Instant.In(loc))
	if local.Before(p.Literal) {
		return local
	}

	return p.Literal
}

// ListedCommunication is a metadata-only whitelisted communication from the portal.
type ListedCommunication struct {
	SourceID          string
	Process           string
	CourtName         *string
	CourtUnit         *string
	CommunicationType string
	IntimationKind    *string
	Personal          *bool
	SealedAtSource    bool
	TermLength        *int32
	TermUnit          *string
	Sent              PortalInstant
	CienciaDueOn      *date.Date
	Status            string
	Aware             *PortalInstant
	Tacit             bool
}

// OpenResult is the result of Abrir Teor (PUT .../comunicacoes/{id}).
type OpenResult struct {
	AlreadyOpened bool
	Content       *models.CommunicationContent
}

// APIError is a safe error holding no URLs, CPFs, or response bodies.
type APIError struct {
	Operation  string
	HTTPStatus *int
	Reason     string
}

// Error implements error.
func (e *APIError) Error() string {
	if e.HTTPStatus != nil {
		return fmt.Sprintf("domicílio %s failed: %s (HTTP %d)", e.Operation, e.Reason, *e.HTTPStatus)
	}

	return fmt.Sprintf("domicílio %s failed: %s", e.Operation, e.Reason)
}

// MessagePT returns a safe user-facing pt-BR error description.
func (e *APIError) MessagePT() string {
	if e.HTTPStatus == nil {
		return "Não foi possível conectar ao Domicílio Judicial Eletrônico."
	}
	switch *e.HTTPStatus {
	case 401, 403:
		return "O Domicílio recusou as credenciais ou o CPF do representante."
	case 429:
		return "O Domicílio limitou as requisições; tente novamente em alguns minutos."
	default:
		return fmt.Sprintf("O Domicílio respondeu com erro (HTTP %d).", *e.HTTPStatus)
	}
}

// API defines the Domicílio portal operations.
type API interface {
	List(ctx context.Context, auth *APIAuth, query ListQuery) ([]ListedCommunication, error)
	Open(ctx context.Context, auth *APIAuth, process, communication string) (OpenResult, error)
	Whoami(ctx context.Context, auth *APIAuth) (string, error)
}

// ParseItem applies strict field whitelisting to ComunicacaoProcessualViewModel,
// dropping linksDocuments, parties, judges, and amounts (J2).
func ParseItem(item map[string]any) (ListedCommunication, bool) {
	sourceID := strField(item, "numeroComunicacao")
	process := strField(item, "numeroProcesso")
	sent, ok := ParsePortalInstant(rawStr(item, "dataComunicacao"))
	if sourceID == nil || process == nil || !ok {
		return ListedCommunication{}, false
	}

	return buildListed(item, *sourceID, *process, sent), true
}

func buildListed(item map[string]any, sourceID, process string, sent PortalInstant) ListedCommunication {
	status := models.DomicilioStatusInProgress
	if s := strField(item, "status"); s != nil {
		status = *s
	}

	return ListedCommunication{
		SourceID: sourceID, Process: process, CourtName: strField(item, "tribunalOrigem"),
		CourtUnit: strField(item, "varaJudicial"), CommunicationType: mapCommType(strField(item, "tipoComunicacao")),
		IntimationKind: strField(item, "tipoIntimacao"), Personal: boolField(item, "ehComunicacaoPessoal"),
		SealedAtSource: isSealedItem(item), TermLength: int32Field(item, "prazo"),
		TermUnit: strField(item, "tipoPrazo"), Sent: sent, CienciaDueOn: parseOptDate(rawStr(item, "dataFinalCiencia")),
		Status: status, Aware: parseOptInstant(rawStr(item, "dataCiente")), Tacit: isTacitItem(item),
	}
}

func isSealedItem(item map[string]any) bool {
	if b := boolField(item, "segredoJustica"); b != nil && *b {
		return true
	}
	lvl := strField(item, "nivelSigilo")

	return lvl != nil && !strings.HasPrefix(*lvl, "0")
}

func isTacitItem(item map[string]any) bool {
	if b := boolField(item, "foiCienciaAutomatica"); b != nil && *b {
		return true
	}
	s := strField(item, "cienciaAutomatica")

	return s != nil && *s == "S"
}

func mapCommType(val *string) string {
	if val == nil {
		return models.DomicilioTypeIntimation
	}
	switch strings.TrimSpace(*val) {
	case "CITACAO", "C":
		return models.DomicilioTypeCitation
	case "INTIMACAO", "I":
		return models.DomicilioTypeIntimation
	case "NOTIFICACAO", "N":
		return models.DomicilioTypeNotification
	case "VISTA", "V":
		return models.DomicilioTypeVista
	case "IPTA", "T":
		return models.DomicilioTypeIPTA
	default:
		return models.DomicilioTypeIntimation
	}
}

// ParsePortalInstant parses "2022-06-08T00:00:00Z", "2022-06-08", or "08/06/2022".
func ParsePortalInstant(value string) (PortalInstant, bool) {
	v := strings.TrimSpace(value)
	if len(v) < 10 {
		return PortalInstant{}, false
	}
	lit, ok := ParseDate(v[:10])
	if !ok {
		return PortalInstant{}, false
	}
	var inst *time.Time
	if len(v) > 10 {
		if t, err := time.Parse(time.RFC3339, v); err == nil {
			inst = &t
		}
	}

	return PortalInstant{Literal: lit, Instant: inst}, true
}

// ParseDate parses YYYY-MM-DD, DD-MM-YYYY, or DD/MM/YYYY.
func ParseDate(value string) (date.Date, bool) {
	v := strings.TrimSpace(value)
	if len(v) >= 10 {
		if d, err := date.Parse(v[:10]); err == nil {
			return d, true
		}
	}

	return parseDMY(v)
}

func parseDMY(v string) (date.Date, bool) {
	parts := strings.FieldsFunc(v, func(r rune) bool { return r == '-' || r == '/' })
	if len(parts) != 3 {
		return date.Date{}, false
	}
	t, err := time.Parse("02/01/2006", parts[0]+"/"+parts[1]+"/"+parts[2])
	if err != nil {
		return date.Date{}, false
	}

	return date.Of(t), true
}

func parseOptDate(raw string) *date.Date {
	if raw == "" {
		return nil
	}
	d, ok := ParseDate(raw)
	if !ok {
		return nil
	}

	return &d
}

func parseOptInstant(raw string) *PortalInstant {
	if raw == "" {
		return nil
	}
	p, ok := ParsePortalInstant(raw)
	if !ok {
		return nil
	}

	return &p
}

func rawStr(item map[string]any, key string) string {
	s, _ := item[key].(string)

	return s
}

func strField(item map[string]any, key string) *string {
	raw, ok := item[key].(string)
	if !ok {
		return nil
	}
	trimmed := strings.TrimSpace(raw)
	if trimmed == "" {
		return nil
	}

	return &trimmed
}

func boolField(item map[string]any, key string) *bool {
	b, ok := item[key].(bool)
	if !ok {
		return nil
	}

	return &b
}

func int32Field(item map[string]any, key string) *int32 {
	switch v := item[key].(type) {
	case float64:
		n := int32(v)
		return &n
	case int64:
		n := int32(v)
		return &n
	case int:
		n := int32(v)
		return &n
	default:
		return nil
	}
}
