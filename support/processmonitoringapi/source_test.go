package processmonitoringapi_test

import (
	"encoding/json"
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/processmonitoringapi"
)

func TestQueryCarriesOnlyDigitsAndCourt(t *testing.T) {
	number, err := cnj.Parse("1000123-35.2024.8.26.0100")
	if err != nil {
		t.Fatalf("parse CNJ: %v", err)
	}
	q := processmonitoringapi.QueryFor(number)
	if q.CNJDigits != "10001233520248260100" {
		t.Errorf("got digits %q, want 10001233520248260100", q.CNJDigits)
	}
	if q.Tribunal != "8.26" {
		t.Errorf("got tribunal %q, want 8.26", q.Tribunal)
	}
}

func TestErrorCodesHavePtBRLabels(t *testing.T) {
	if !strings.Contains(processmonitoringapi.ErrorLabel(processmonitoringapi.ReasonRateLimited), "Limite") {
		t.Errorf("expected Limite in rate_limited label")
	}
	if !strings.Contains(processmonitoringapi.ErrorLabel("something_else"), "Falha") {
		t.Errorf("expected Falha in fallback label")
	}
}

func TestParsesAssumedShapeAndSkipsIncompleteSteps(t *testing.T) {
	raw := json.RawMessage(`{"page_data": [{"response_data": {"steps": [
		{"step_id": "a1", "step_date": "2026-12-01T13:00:00Z", "step_type": "Juntada", "content": "Petição juntada"},
		{"step_id": "", "step_date": "2026-12-01", "content": "sem id"},
		{"step_id": "a2", "step_date": "not a date", "content": "sem data"},
		{"step_id": "a3", "step_date": "2026-12-02", "content": "Conclusos"}
	]}}]}`)
	movements := processmonitoringapi.ParseSteps(raw)
	if len(movements) != 2 || movements[0].SourceMovementID != "a1" || *movements[0].Code != "Juntada" || movements[1].SourceMovementID != "a3" {
		t.Fatalf("unexpected movements: %+v", movements)
	}
	if pending := processmonitoringapi.ParseSteps(json.RawMessage(`{"status": "processing"}`)); pending != nil {
		t.Errorf("expected nil while processing, got %v", pending)
	}
}
