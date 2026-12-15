// Package processmonitoringapi provides the commercial court-movement aggregator
// abstraction (#70, ADR 0073). Only the 20 CNJ digits and J.TR court code ever
// leave ActaZ; errors hold fixed reason codes only.
package processmonitoringapi

import (
	"context"
	"strings"

	"github.com/luisfelipeluis49/actaz/support/cnj"
)

// Fixed error reason codes; never store URLs, response bodies, or CNJ numbers.
const (
	ReasonRateLimited  = "rate_limited"
	ReasonUnauthorized = "unauthorized"
	ReasonUnavailable  = "unavailable"
	ReasonBadResponse  = "bad_response"
	ReasonPending      = "pending"
	ReasonInvalidCNJ   = "invalid_cnj"
)

// Source fetches court movements for one judicial case.
type Source interface {
	Key() string
	Fetch(ctx context.Context, q MovementQuery) ([]RawMovement, error)
}

// MovementQuery is the only data sent to a provider: 20 CNJ digits and J.TR court code.
type MovementQuery struct {
	CNJDigits string
	Tribunal  string
}

// RawMovement is one movement returned by a provider.
type RawMovement struct {
	SourceMovementID string
	OccurredUnix     int64
	Code             *string
	Description      string
}

// SourceError is a provider failure carrying a fixed reason code only.
type SourceError struct {
	HTTPStatus *int
	Reason     string
}

// Error implements error without exposing URLs, bodies, or CNJ numbers.
func (e *SourceError) Error() string {
	return "process source failed: " + e.Reason
}

// IsRateLimited reports whether the failure was HTTP 429.
func (e *SourceError) IsRateLimited() bool {
	return e != nil && e.Reason == ReasonRateLimited
}

// QueryFor builds a MovementQuery from a parsed CNJ number.
func QueryFor(number cnj.Number) MovementQuery {
	masked := number.String()
	parts := strings.Split(masked, ".")
	tribunal := ""
	if len(parts) >= 4 {
		tribunal = parts[2] + "." + parts[3]
	}

	return MovementQuery{CNJDigits: DigitsOnly(masked), Tribunal: tribunal}
}

// DigitsOnly keeps ASCII digits from raw.
func DigitsOnly(raw string) string {
	var b strings.Builder
	for i := 0; i < len(raw); i++ {
		if raw[i] >= '0' && raw[i] <= '9' {
			b.WriteByte(raw[i])
		}
	}

	return b.String()
}

// ErrorLabel returns the pt-BR user-facing label for a stored error code.
func ErrorLabel(code string) string {
	labels := map[string]string{
		ReasonRateLimited:  "Limite de consultas do provedor atingido; a verificação será refeita no próximo ciclo.",
		ReasonUnauthorized: "O provedor recusou a chave de acesso.",
		ReasonUnavailable:  "O provedor não respondeu.",
		ReasonBadResponse:  "Resposta inesperada do provedor.",
		ReasonPending:      "O provedor ainda está processando a consulta.",
		ReasonInvalidCNJ:   "O número CNJ do processo é inválido.",
	}
	if label, ok := labels[code]; ok {
		return label
	}

	return "Falha na última verificação."
}
