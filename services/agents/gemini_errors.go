package agents

import (
	"encoding/json"
	"math"
	"strconv"
	"strings"
)

type errorRule struct {
	names []string
	kind  Kind
}

// Gemini Interactions codes are allowlisted. Provider messages are ignored on
// purpose: they can contain request content or other unsafe diagnostics.
var errorRules = []errorRule{
	{[]string{"model_not_found"}, ErrModelUnavailable},
	{[]string{"payment_required", "failed_precondition"}, ErrBillingRequired},
	{[]string{"resource_exhausted", "quota_exceeded"}, ErrQuotaExhausted},
	{[]string{"rate_limit_exceeded", "too_many_requests"}, ErrRateLimited},
	{[]string{"authentication", "unauthenticated", "permission_denied"}, ErrAuthentication},
	{[]string{"invalid_request", "invalid_argument", "not_found"}, ErrRequestInvalid},
	{[]string{"deadline_exceeded"}, ErrTimeout},
	{[]string{"api_error", "internal", "service_unavailable", "unavailable"}, ErrTransport},
}

func (r errorRule) matches(code, status string) bool {
	for _, name := range r.names {
		if code == name || status == name {
			return true
		}
	}

	return false
}

type providerError struct {
	Code    string `json:"code"`
	Status  string `json:"status"`
	Details []struct {
		RetryDelay *string `json:"retryDelay"`
	} `json:"details"`
}

func readProviderError(body []byte) providerError {
	var payload struct {
		Error json.RawMessage `json:"error"`
	}
	_ = json.Unmarshal(body, &payload)
	var detail providerError
	_ = json.Unmarshal(payload.Error, &detail)
	detail.Code, detail.Status = strings.ToLower(detail.Code), strings.ToLower(detail.Status)

	return detail
}

// retry is the Retry-After header, else the first retryDelay detail.
func (e providerError) retry(header string) *uint64 {
	if secs := retryAfter(header); secs != nil {
		return secs
	}
	for _, detail := range e.Details {
		if detail.RetryDelay != nil {
			return retryDelay(*detail.RetryDelay)
		}
	}

	return nil
}

// classifyError maps a non-2xx provider answer to a typed error.
func classifyError(response *HTTPResponse) *Error {
	detail := readProviderError(response.Body)
	retry := detail.retry(response.Headers["retry-after"])
	for _, rule := range errorRules {
		if rule.matches(detail.Code, detail.Status) {
			return WithRetry(rule.kind, retryFor(rule.kind, retry))
		}
	}

	return classifyStatus(response.Status, detail.Status, retry)
}

func retryFor(kind Kind, retry *uint64) *uint64 {
	if kind == ErrQuotaExhausted || kind == ErrRateLimited {
		return retry
	}

	return nil
}

func classifyStatus(status int, providerStatus string, retry *uint64) *Error {
	switch {
	case status == 401 || status == 403:
		return New(ErrAuthentication)
	case status == 402:
		return New(ErrBillingRequired)
	case status == 429 && providerStatus == "resource_exhausted":
		return WithRetry(ErrQuotaExhausted, retry)
	case status == 429:
		return WithRetry(ErrRateLimited, retry)
	case status == 408 || status == 504:
		return New(ErrTimeout)
	case status == 400 || status == 404 || status == 413 || status == 422:
		return New(ErrRequestInvalid)
	case status >= 500 && status <= 599:
		return New(ErrTransport)
	}

	return New(ErrInvalidResponse)
}

func retryAfter(header string) *uint64 {
	value, err := strconv.ParseUint(strings.TrimSpace(header), 10, 64)
	if err != nil {
		return nil
	}

	return &value
}

// retryDelay reads a protobuf duration such as "23s" and rounds it up.
func retryDelay(delay string) *uint64 {
	text, ok := strings.CutSuffix(strings.TrimSpace(delay), "s")
	seconds, err := strconv.ParseFloat(text, 64)
	if !ok || err != nil || math.IsInf(seconds, 0) || math.IsNaN(seconds) || seconds < 0 {
		return nil
	}
	value := uint64(math.Ceil(seconds))

	return &value
}
