package docvalidation

import (
	"fmt"
	"slices"
	"strings"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
)

// MaxModelOutputBytes caps raw LLM output accepted before JSON parsing.
const (
	MaxModelOutputBytes = 16 * 1024
	maxIssues           = 20
	maxIssueChars       = 300
	maxSummaryChars     = 1000
)

var (
	allowedLegibility   = []string{"ok", "poor", "unreadable", "indeterminado"}
	allowedHolderMatch  = []string{"match", "mismatch", "indeterminado"}
	allowedCompleteness = []string{"complete", "incomplete", "indeterminado"}
	allowedConfidence   = []string{"high", "medium", "low", "indeterminado"}
)

// ModelValidationOutput is the structured JSON emitted by the LLM.
type ModelValidationOutput struct {
	DetectedKind       string   `json:"detected_kind"`
	Legibility         string   `json:"legibility"`
	DetectedIssueDate  *string  `json:"detected_issue_date"`
	DetectedExpiryDate *string  `json:"detected_expiry_date"`
	HolderNameMatches  string   `json:"holder_name_matches"`
	Completeness       string   `json:"completeness"`
	Confidence         string   `json:"confidence"`
	Issues             []string `json:"issues"`
	Summary            string   `json:"summary"`
}

// DeterministicEvaluation is the server-computed validation finding.
type DeterministicEvaluation struct {
	Outcome            string
	DetectedKind       string
	KindMatches        *bool
	Legibility         string
	DetectedIssueDate  *date.Date
	DetectedExpiryDate *date.Date
	AgeDays            *int32
	WithinMaxAge       *bool
	HolderNameMatches  string
	Completeness       string
	Confidence         string
	Issues             []string
	Summary            string
}

// EvaluateFindings applies deterministic age, expiry, kind, and indeterminado rules (AGENTS.md §5.5).
func EvaluateFindings(expectedKind string, maxAgeDays *int32, out ModelValidationOutput, today date.Date) DeterministicEvaluation {
	eval := initEvaluation(out)
	eval.KindMatches = evaluateKind(expectedKind, eval.DetectedKind, &eval.Issues)
	eval.AgeDays, eval.WithinMaxAge = evaluateDates(maxAgeDays, eval.DetectedIssueDate, eval.DetectedExpiryDate, today, &eval.Issues)
	evaluateQuality(eval.Legibility, eval.HolderNameMatches, eval.Completeness, &eval.Issues)
	eval.Outcome = resolveOutcome(eval, maxAgeDays)
	eval.Issues = clampIssues(eval.Issues)
	eval.Summary = resolveSummary(out.Summary, eval.Outcome)

	return eval
}

func initEvaluation(out ModelValidationOutput) DeterministicEvaluation {
	return DeterministicEvaluation{
		DetectedKind:       normalizeEnum(out.DetectedKind, models.DetectedKinds, "indeterminado"),
		Legibility:         normalizeEnum(out.Legibility, allowedLegibility, "indeterminado"),
		DetectedIssueDate:  parseOptionalDate(out.DetectedIssueDate),
		DetectedExpiryDate: parseOptionalDate(out.DetectedExpiryDate),
		HolderNameMatches:  normalizeEnum(out.HolderNameMatches, allowedHolderMatch, "indeterminado"),
		Completeness:       normalizeEnum(out.Completeness, allowedCompleteness, "indeterminado"),
		Confidence:         normalizeEnum(out.Confidence, allowedConfidence, "indeterminado"),
		Issues:             initialIssues(out.Issues),
	}
}

func initialIssues(raw []string) []string {
	issues := make([]string, 0, min(len(raw), maxIssues))
	for _, item := range raw {
		if trimmed := truncateChars(item, maxIssueChars); trimmed != "" {
			issues = append(issues, trimmed)
		}
		if len(issues) >= maxIssues {
			break
		}
	}

	return issues
}

func evaluateKind(expectedKind, detectedKind string, issues *[]string) *bool {
	if detectedKind == "indeterminado" {
		pushUnique(issues, "Tipo de documento não pôde ser identificado com segurança.")
		return nil
	}
	matches := detectedKind == expectedKind
	if !matches {
		pushUnique(issues, fmt.Sprintf("Tipo de documento divergente: identificado como %s (esperado: %s).",
			models.ExpectedKindLabelPT(detectedKind), models.ExpectedKindLabelPT(expectedKind)))
	}

	return &matches
}

func evaluateDates(maxAgeDays *int32, issueDate, expiryDate *date.Date, today date.Date, issues *[]string) (*int32, *bool) {
	ageDays := computeAgeDays(issueDate, today)
	future := ageDays != nil && *ageDays < 0
	if future {
		pushUnique(issues, "Data de emissão posterior à data atual.")
	}
	expired := checkExpiry(expiryDate, today, issues)
	if expired || future {
		f := false
		return ageDays, &f
	}

	return ageDays, checkMaxAge(maxAgeDays, ageDays, expiryDate, issues)
}

func checkExpiry(expiry *date.Date, today date.Date, issues *[]string) bool {
	if expiry == nil || !expiry.Before(today) {
		return false
	}
	pushUnique(issues, fmt.Sprintf("Documento vencido em %02d/%02d/%04d.", expiry.Day, expiry.Month, expiry.Year))

	return true
}

func checkMaxAge(maxAgeDays, ageDays *int32, expiryDate *date.Date, issues *[]string) *bool {
	if maxAgeDays != nil {
		return checkMaxAgeLimit(*maxAgeDays, ageDays, issues)
	}
	if expiryDate != nil {
		t := true
		return &t
	}

	return nil
}

func checkMaxAgeLimit(limit int32, ageDays *int32, issues *[]string) *bool {
	if ageDays == nil {
		pushUnique(issues, fmt.Sprintf("Não foi possível verificar a data de emissão para o limite de %d dias.", limit))
		return nil
	}
	ok := *ageDays <= limit
	if !ok {
		pushUnique(issues, fmt.Sprintf("Documento emitido há %d dias, acima do limite de %d dias.", *ageDays, limit))
	}

	return &ok
}

func evaluateQuality(legibility, holderMatch, completeness string, issues *[]string) {
	if msg, ok := legibilityMessages[legibility]; ok {
		pushUnique(issues, msg)
	}
	if msg, ok := holderMessages[holderMatch]; ok {
		pushUnique(issues, msg)
	}
	if msg, ok := completenessMessages[completeness]; ok {
		pushUnique(issues, msg)
	}
}

var legibilityMessages = map[string]string{
	"poor":          "Legibilidade baixa; recomenda-se conferência manual.",
	"unreadable":    "Documento ilegível.",
	"indeterminado": "Legibilidade não pôde ser determinada.",
}

var holderMessages = map[string]string{
	"mismatch":      "Nome do titular diverge do contato vinculado.",
	"indeterminado": "Não foi possível confirmar se o titular corresponde ao contato.",
}

var completenessMessages = map[string]string{
	"incomplete":    "Documento aparenta estar incompleto ou cortado.",
	"indeterminado": "Completude do documento indeterminada.",
}

func resolveOutcome(eval DeterministicEvaluation, maxAgeDays *int32) string {
	needsAttention := eval.KindMatches == nil || !*eval.KindMatches ||
		(eval.WithinMaxAge != nil && !*eval.WithinMaxAge) ||
		(maxAgeDays != nil && eval.WithinMaxAge == nil) ||
		eval.Legibility != "ok" || eval.HolderNameMatches != "match" || eval.Completeness != "complete" ||
		eval.Confidence == "low" || eval.Confidence == "indeterminado" || len(eval.Issues) > 0
	if needsAttention {
		return "requer_atencao"
	}

	return "ok"
}

func resolveSummary(raw, outcome string) string {
	if trimmed := strings.TrimSpace(raw); trimmed != "" {
		return truncateChars(trimmed, maxSummaryChars)
	}
	if outcome == "ok" {
		return "Documento compatível com os critérios exigidos; aguarda confirmação da equipe."
	}

	return "Documento requer atenção da equipe antes da aprovação."
}

func normalizeEnum(raw string, allowed []string, fallback string) string {
	trimmed := strings.ToLower(strings.TrimSpace(raw))
	if slices.Contains(allowed, trimmed) {
		return trimmed
	}

	return fallback
}

func parseOptionalDate(raw *string) *date.Date {
	if raw == nil {
		return nil
	}
	trimmed := strings.TrimSpace(*raw)
	if trimmed == "" || strings.EqualFold(trimmed, "indeterminado") {
		return nil
	}
	d, err := date.Parse(trimmed)
	if err != nil {
		return nil
	}

	return &d
}

func computeAgeDays(issued *date.Date, today date.Date) *int32 {
	if issued == nil {
		return nil
	}
	from := time.Date(issued.Year, issued.Month, issued.Day, 0, 0, 0, 0, time.UTC)
	to := time.Date(today.Year, today.Month, today.Day, 0, 0, 0, 0, time.UTC)
	days := int32(to.Sub(from) / (24 * time.Hour))

	return &days
}

func pushUnique(list *[]string, item string) {
	if len(*list) >= maxIssues || slices.Contains(*list, item) {
		return
	}
	*list = append(*list, truncateChars(item, maxIssueChars))
}

func clampIssues(issues []string) []string {
	if len(issues) <= maxIssues {
		return issues
	}

	return issues[:maxIssues]
}

func truncateChars(text string, limit int) string {
	runes := []rune(strings.TrimSpace(text))
	if len(runes) <= limit {
		return string(runes)
	}

	return string(runes[:max(limit-1, 0)]) + "…"
}
