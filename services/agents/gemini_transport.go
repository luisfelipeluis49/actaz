package agents

import (
	"bytes"
	"context"
	"errors"
	"io"
	"net/http"
	"strings"
)

// HTTPTransport is the live transport: one POST, no redirects, the key in a header.
type HTTPTransport struct{}

// Send posts the request body to the provider.
func (HTTPTransport) Send(ctx context.Context, request HTTPRequest) (*HTTPResponse, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, request.URL, bytes.NewReader(request.Body))
	if err != nil {
		return nil, ErrTransportNetwork
	}
	req.Header.Set("x-goog-api-key", request.APIKey.Reveal())
	req.Header.Set("Content-Type", "application/json")
	client := &http.Client{
		Timeout:       request.Timeout,
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}

	return readResponse(client, req)
}

func readResponse(client *http.Client, req *http.Request) (*HTTPResponse, error) {
	response, err := client.Do(req)
	if err != nil {
		return nil, transportError(err)
	}
	defer func() { _ = response.Body.Close() }()
	body, err := io.ReadAll(response.Body)
	if err != nil {
		return nil, transportError(err)
	}

	return &HTTPResponse{Status: response.StatusCode, Headers: lowerHeaders(response.Header), Body: body}, nil
}

func transportError(err error) error {
	var timeout interface{ Timeout() bool }
	if errors.Is(err, context.DeadlineExceeded) || (errors.As(err, &timeout) && timeout.Timeout()) {
		return ErrTransportTimeout
	}

	return ErrTransportNetwork
}

func lowerHeaders(header http.Header) map[string]string {
	out := map[string]string{}
	for name, values := range header {
		if len(values) > 0 {
			out[strings.ToLower(name)] = values[0]
		}
	}

	return out
}

// NoNetworkTransport fails any call loudly: a test that reaches a provider
// without installing an explicit fake transport is a bug.
type NoNetworkTransport struct{}

// Send panics, as the Rust NoNetworkGeminiTransport does.
func (NoNetworkTransport) Send(context.Context, HTTPRequest) (*HTTPResponse, error) {
	panic("unexpected Gemini request in test; install an explicit fake transport")
}
