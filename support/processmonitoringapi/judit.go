package processmonitoringapi

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"time"

	"github.com/luisfelipeluis49/actaz/support/zone"
)

// JuditKey is the provider key stored for JuditSource.
const JuditKey = "judit"

const (
	juditTimeout = 20 * time.Second
	readAttempts = 3
	readDelay    = 2 * time.Second
	maxSteps     = 500
	maxReqIDLen  = 80
)

// JuditSource is the Judit API implementation of Source (#70, ADR 0073).
type JuditSource struct {
	client  *http.Client
	baseURL string
	apiKey  string
}

// NewJuditSource builds a JuditSource with redirects disabled and a 20s timeout.
func NewJuditSource(baseURL, apiKey string) *JuditSource {
	client := &http.Client{
		Timeout: juditTimeout,
		CheckRedirect: func(*http.Request, []*http.Request) error {
			return http.ErrUseLastResponse
		},
	}

	return &JuditSource{
		client:  client,
		baseURL: strings.TrimRight(strings.TrimSpace(baseURL), "/"),
		apiKey:  strings.TrimSpace(apiKey),
	}
}

// Key returns "judit".
func (*JuditSource) Key() string { return JuditKey }

// Fetch submits a CNJ lookup to Judit and polls for the resulting steps.
func (s *JuditSource) Fetch(ctx context.Context, q MovementQuery) ([]RawMovement, error) {
	requestID, err := s.createRequest(ctx, q.CNJDigits)
	if err != nil {
		return nil, err
	}

	return s.pollResponses(ctx, requestID)
}

func (s *JuditSource) createRequest(ctx context.Context, cnjDigits string) (string, error) {
	body, err := marshalLookupRequest(cnjDigits)
	if err != nil {
		return "", &SourceError{Reason: ReasonBadResponse}
	}
	var res struct {
		RequestID string `json:"request_id"`
	}
	if err := s.doJSON(ctx, http.MethodPost, s.baseURL+"/requests", bytes.NewReader(body), &res); err != nil {
		return "", err
	}
	if !validRequestID(res.RequestID) {
		return "", &SourceError{Reason: ReasonBadResponse}
	}

	return res.RequestID, nil
}

func marshalLookupRequest(cnjDigits string) ([]byte, error) {
	return json.Marshal(map[string]any{
		"search": map[string]string{
			"search_type": "lawsuit_cnj", "search_key": cnjDigits, "response_type": "lawsuit",
		},
	})
}

func (s *JuditSource) pollResponses(ctx context.Context, requestID string) ([]RawMovement, error) {
	url := s.baseURL + "/responses?request_id=" + requestID + "&page_size=100"
	for attempt := range readAttempts {
		if err := waitAttempt(ctx, attempt); err != nil {
			return nil, err
		}
		movements, err := s.readOnce(ctx, url)
		if err != nil {
			return nil, err
		}
		if movements != nil {
			return movements, nil
		}
	}

	return nil, &SourceError{Reason: ReasonPending}
}

func waitAttempt(ctx context.Context, attempt int) error {
	if attempt == 0 {
		return nil
	}
	timer := time.NewTimer(readDelay)
	defer timer.Stop()
	select {
	case <-timer.C:
		return nil
	case <-ctx.Done():
		return &SourceError{Reason: ReasonUnavailable}
	}
}

func (s *JuditSource) readOnce(ctx context.Context, url string) ([]RawMovement, error) {
	var raw json.RawMessage
	if err := s.doJSON(ctx, http.MethodGet, url, nil, &raw); err != nil {
		return nil, err
	}

	return ParseSteps(raw), nil
}

func (s *JuditSource) doJSON(ctx context.Context, method, url string, body io.Reader, out any) error {
	req, err := http.NewRequestWithContext(ctx, method, url, body)
	if err != nil {
		return &SourceError{Reason: ReasonUnavailable}
	}
	req.Header.Set("api-key", s.apiKey)
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	resp, err := s.client.Do(req)
	if err != nil {
		return &SourceError{Reason: ReasonUnavailable}
	}
	defer func() { _ = resp.Body.Close() }()

	return decodeResponse(resp, out)
}

func decodeResponse(resp *http.Response, out any) error {
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return statusError(resp.StatusCode)
	}
	if err := json.NewDecoder(resp.Body).Decode(out); err != nil {
		status := resp.StatusCode
		return &SourceError{HTTPStatus: &status, Reason: ReasonBadResponse}
	}

	return nil
}

func statusError(status int) *SourceError {
	reason := ReasonUnavailable
	switch status {
	case http.StatusTooManyRequests:
		reason = ReasonRateLimited
	case http.StatusUnauthorized, http.StatusForbidden:
		reason = ReasonUnauthorized
	}

	return &SourceError{HTTPStatus: &status, Reason: reason}
}

func validRequestID(id string) bool {
	if id == "" || len(id) > maxReqIDLen {
		return false
	}
	for i := 0; i < len(id); i++ {
		if !isReqIDChar(id[i]) {
			return false
		}
	}

	return true
}

func isReqIDChar(c byte) bool {
	return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-'
}

type juditResponse struct {
	PageData []struct {
		ResponseData struct {
			Steps []juditStep `json:"steps"`
		} `json:"response_data"`
	} `json:"page_data"`
}

type juditStep struct {
	StepID   string `json:"step_id"`
	StepDate string `json:"step_date"`
	StepType string `json:"step_type"`
	Content  string `json:"content"`
}

// ParseSteps extracts up to 500 movements from a Judit response payload.
// Returns nil when page_data is absent (still processing).
func ParseSteps(raw json.RawMessage) []RawMovement {
	var envelope struct {
		PageData json.RawMessage `json:"page_data"`
	}
	if err := json.Unmarshal(raw, &envelope); err != nil || len(envelope.PageData) == 0 || string(envelope.PageData) == "null" {
		return nil
	}
	var parsed juditResponse
	if err := json.Unmarshal(raw, &parsed); err != nil {
		return nil
	}
	out := make([]RawMovement, 0)
	for _, page := range parsed.PageData {
		out = appendPageSteps(out, page.ResponseData.Steps)
	}

	return out
}

func appendPageSteps(out []RawMovement, steps []juditStep) []RawMovement {
	for i, step := range steps {
		if i >= maxSteps {
			break
		}
		if m, ok := parseStep(step); ok {
			out = append(out, m)
		}
	}

	return out
}

func parseStep(step juditStep) (RawMovement, bool) {
	occurredUnix, ok := parseUnix(step.StepDate)
	if !ok || step.StepID == "" || strings.TrimSpace(step.Content) == "" {
		return RawMovement{}, false
	}
	var code *string
	if step.StepType != "" {
		c := step.StepType
		code = &c
	}

	return RawMovement{
		SourceMovementID: step.StepID,
		OccurredUnix:     occurredUnix,
		Code:             code,
		Description:      step.Content,
	}, true
}

func parseUnix(text string) (int64, bool) {
	if t, err := time.Parse(time.RFC3339, text); err == nil {
		return t.Unix(), true
	}
	if len(text) < 10 {
		return 0, false
	}
	d, err := time.ParseInLocation("2006-01-02", text[:10], zone.Location)
	if err != nil {
		return 0, false
	}

	return d.Unix(), true
}
