package signingapi

import (
	"bytes"
	"context"
	"encoding/base64"
	"encoding/json"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"

	"go.laravel.com/web"
)

// MaxSignedFileBytes is the largest signed PDF accepted from the provider (25 MB).
const MaxSignedFileBytes = 25 * 1024 * 1024

const zapsignTimeout = 20 * time.Second

func hostAllowed(host string) bool {
	h := strings.ToLower(host)
	if h == "zapsign.com.br" || strings.HasSuffix(h, ".zapsign.com.br") {
		return true
	}

	return strings.HasSuffix(h, ".amazonaws.com") &&
		(strings.HasPrefix(h, "s3.") || strings.HasPrefix(h, "s3-") ||
			strings.Contains(h, ".s3.") || strings.Contains(h, ".s3-"))
}

// SignedFileURLAllowed reports whether raw is an https URL on the ZapSign or S3 host allowlist,
// with no embedded credentials and no explicit port.
func SignedFileURLAllowed(raw string) bool {
	u, err := url.Parse(raw)
	if err != nil || u.Scheme != "https" || u.User != nil {
		return false
	}
	if u.Host == "" || u.Port() != "" {
		return false
	}

	return hostAllowed(u.Hostname())
}

// ByteCap accumulates a streamed download and fails as soon as it exceeds Limit.
type ByteCap struct {
	limit int
	buf   []byte
}

// NewByteCap creates a ByteCap that accepts at most limit bytes.
func NewByteCap(limit int) *ByteCap {
	return &ByteCap{limit: limit}
}

func tooLargeErr() error {
	return &web.Error{Status: http.StatusBadGateway, Message: "O documento assinado excede o tamanho máximo permitido."}
}

// Declare checks an announced Content-Length against the cap.
func (b *ByteCap) Declare(length int64) error {
	if length < 0 || length > int64(b.limit) {
		return tooLargeErr()
	}

	return nil
}

// Push appends chunk if doing so stays within the cap.
func (b *ByteCap) Push(chunk []byte) error {
	if len(chunk) > b.limit-len(b.buf) {
		return tooLargeErr()
	}
	b.buf = append(b.buf, chunk...)

	return nil
}

// Bytes returns the accumulated bytes.
func (b *ByteCap) Bytes() []byte { return b.buf }

// ZapSignSigner implements Signer against the ZapSign REST API.
type ZapSignSigner struct {
	client  *http.Client
	baseURL string
	token   string
}

// NewZapSignSigner builds a ZapSignSigner with redirects disabled.
func NewZapSignSigner(baseURL, token string) *ZapSignSigner {
	client := &http.Client{
		Timeout: zapsignTimeout,
		CheckRedirect: func(*http.Request, []*http.Request) error {
			return http.ErrUseLastResponse
		},
	}

	return &ZapSignSigner{
		client:  client,
		baseURL: strings.TrimRight(baseURL, "/"),
		token:   strings.TrimSpace(token),
	}
}

// Provider returns "zapsign".
func (*ZapSignSigner) Provider() string { return "zapsign" }

// Send uploads the PDF to ZapSign and returns its document token.
func (z *ZapSignSigner) Send(ctx context.Context, doc OutboundDocument) (string, error) {
	payload := buildZapSignPayload(doc)
	raw, err := json.Marshal(payload)
	if err != nil {
		return "", err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, z.baseURL+"/api/v1/docs/", bytes.NewReader(raw))
	if err != nil {
		return "", err
	}
	req.Header.Set("Authorization", "Bearer "+z.token)
	req.Header.Set("Content-Type", "application/json")

	return z.doCreate(req)
}

func buildZapSignPayload(doc OutboundDocument) map[string]any {
	signers := make([]map[string]any, 0, len(doc.Signers))
	for _, s := range doc.Signers {
		signers = append(signers, map[string]any{
			"name": s.Name, "email": s.Email, "send_automatic_email": true,
		})
	}

	return map[string]any{
		"name":        doc.ExternalRef,
		"external_id": doc.ExternalRef,
		"lang":        "pt-br",
		"base64_pdf":  base64.StdEncoding.EncodeToString(doc.PDF),
		"signers":     signers,
		"webhook_url": doc.CallbackURL,
	}
}

func (z *ZapSignSigner) doCreate(req *http.Request) (string, error) {
	resp, err := z.client.Do(req)
	if err != nil {
		return "", &web.Error{Status: http.StatusBadGateway, Message: "O provedor de assinatura não respondeu."}
	}
	defer func() { _ = resp.Body.Close() }()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return "", &web.Error{Status: http.StatusBadGateway, Message: "O provedor de assinatura recusou o envio."}
	}

	return decodeDocToken(resp.Body)
}

func decodeDocToken(body io.Reader) (string, error) {
	var parsed struct {
		Token string `json:"token"`
	}
	if err := json.NewDecoder(io.LimitReader(body, 1<<20)).Decode(&parsed); err != nil {
		return "", &web.Error{Status: http.StatusBadGateway, Message: "Resposta inválida do provedor de assinatura."}
	}
	if parsed.Token == "" || len(parsed.Token) > 160 {
		return "", &web.Error{Status: http.StatusBadGateway, Message: "Resposta inválida do provedor de assinatura."}
	}

	return parsed.Token, nil
}

// Fetch polls ZapSign for the current document state and downloads the signed PDF when ready.
func (z *ZapSignSigner) Fetch(ctx context.Context, providerRef string) (ProviderState, error) {
	endpoint := z.baseURL + "/api/v1/docs/" + url.PathEscape(providerRef) + "/"
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, endpoint, nil)
	if err != nil {
		return ProviderState{}, err
	}
	req.Header.Set("Authorization", "Bearer "+z.token)

	return z.doFetch(ctx, req)
}

func (z *ZapSignSigner) doFetch(ctx context.Context, req *http.Request) (ProviderState, error) {
	resp, err := z.client.Do(req)
	if err != nil {
		return ProviderState{}, &web.Error{Status: http.StatusBadGateway, Message: "O provedor de assinatura não respondeu."}
	}
	defer func() { _ = resp.Body.Close() }()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return ProviderState{}, &web.Error{Status: http.StatusBadGateway, Message: "O provedor de assinatura não respondeu."}
	}

	return z.parseFetchBody(ctx, resp.Body)
}

func (z *ZapSignSigner) parseFetchBody(ctx context.Context, body io.Reader) (ProviderState, error) {
	var parsed struct {
		Status     string  `json:"status"`
		SignedFile *string `json:"signed_file"`
	}
	if err := json.NewDecoder(io.LimitReader(body, 1<<20)).Decode(&parsed); err != nil {
		return ProviderState{}, &web.Error{Status: http.StatusBadGateway, Message: "Resposta inválida do provedor de assinatura."}
	}
	switch parsed.Status {
	case "signed", "completed":
		return z.downloadSignedPDF(ctx, parsed.SignedFile)
	case "refused", "canceled", "cancelled":
		return ProviderState{Status: ProviderRefused}, nil
	default:
		return ProviderState{Status: ProviderPending}, nil
	}
}

func (z *ZapSignSigner) downloadSignedPDF(ctx context.Context, fileURL *string) (ProviderState, error) {
	if fileURL == nil || *fileURL == "" {
		return ProviderState{Status: ProviderPending}, nil
	}
	if !SignedFileURLAllowed(*fileURL) {
		return ProviderState{}, &web.Error{Status: http.StatusBadGateway, Message: "Endereço do documento assinado não permitido."}
	}
	data, err := z.fetchBytes(ctx, *fileURL)
	if err != nil {
		return ProviderState{}, err
	}

	return ProviderState{Status: ProviderSigned, SignedPDF: data}, nil
}

func (z *ZapSignSigner) fetchBytes(ctx context.Context, fileURL string) ([]byte, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, fileURL, nil)
	if err != nil {
		return nil, err
	}
	resp, err := z.client.Do(req)
	if err != nil || resp.StatusCode < 200 || resp.StatusCode >= 300 {
		if resp != nil {
			_ = resp.Body.Close()
		}
		return nil, &web.Error{Status: http.StatusBadGateway, Message: "Não foi possível baixar o documento assinado."}
	}
	defer func() { _ = resp.Body.Close() }()

	return readCappedBody(resp.Body, resp.ContentLength)
}

func readCappedBody(body io.Reader, contentLength int64) ([]byte, error) {
	capBuf := NewByteCap(MaxSignedFileBytes)
	if contentLength > 0 {
		if err := capBuf.Declare(contentLength); err != nil {
			return nil, err
		}
	}

	return streamIntoCap(body, capBuf)
}

func streamIntoCap(body io.Reader, capBuf *ByteCap) ([]byte, error) {
	chunk := make([]byte, 32*1024)
	for {
		n, err := body.Read(chunk)
		if n > 0 {
			if pushErr := capBuf.Push(chunk[:n]); pushErr != nil {
				return nil, pushErr
			}
		}
		if err == io.EOF {
			return capBuf.Bytes(), nil
		}
		if err != nil {
			return nil, &web.Error{Status: http.StatusBadGateway, Message: "Não foi possível baixar o documento assinado."}
		}
	}
}
