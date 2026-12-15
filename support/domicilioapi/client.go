package domicilioapi

import (
	"context"
	"encoding/json"
	"net/url"
	"strconv"
	"strings"
	"sync"
	"time"

	"go.laravel.com/httpclient"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/ratelimit"
)

const (
	whoamiPath = "/api/v1/eu"
	listPath   = "/api/v1/comunicacoes"
	pageSize   = 100
	maxPages   = 50
	maxRetries = 3
)

var (
	domicilioLimiter     *ratelimit.RateLimiter
	domicilioLimiterOnce sync.Once
)

// Limiter returns the process-wide rate limiter for Domicílio requests.
func Limiter() *ratelimit.RateLimiter {
	domicilioLimiterOnce.Do(func() {
		domicilioLimiter = ratelimit.New(ratelimit.NewSystemClock())
	})

	return domicilioLimiter
}

// OpenPath formats the full-text endpoint path keeping only safe segment chars.
func OpenPath(process, communication string) string {
	return "/api/v1/processos/" + urlSegment(process) + "/comunicacoes/" + urlSegment(communication)
}

// Client implements API against the CNJ Domicílio Judicial Eletrônico REST API.
type Client struct {
	baseURL  string
	tokenURL string
	limiter  *ratelimit.RateLimiter
}

// NewClient builds a Client sharing the process-wide limiter.
func NewClient(baseURL, tokenURL string) *Client {
	return NewClientWithLimiter(baseURL, tokenURL, Limiter())
}

// NewClientWithLimiter builds a Client with an injectable limiter (for tests).
func NewClientWithLimiter(baseURL, tokenURL string, limiter *ratelimit.RateLimiter) *Client {
	return &Client{
		baseURL: strings.TrimRight(baseURL, "/"), tokenURL: tokenURL, limiter: limiter,
	}
}

// List fetches all pages of communication metadata for query. Never opens anything.
func (c *Client) List(ctx context.Context, auth *APIAuth, query ListQuery) ([]ListedCommunication, error) {
	if auth.TenantID == nil {
		return nil, apiErr("list", nil, "missing tenant")
	}
	token, err := c.token(ctx, auth, "list")
	if err != nil {
		return nil, err
	}

	return c.fetchAllPages(ctx, auth, token, query)
}

func (c *Client) fetchAllPages(ctx context.Context, auth *APIAuth, token string, q ListQuery) ([]ListedCommunication, error) {
	var items []ListedCommunication
	for page := range maxPages {
		data, totalPages, err := c.fetchPage(ctx, auth, token, q, page)
		if err != nil {
			return nil, err
		}
		items = append(items, collectParsedItems(data)...)
		if len(data) < pageSize || page+1 >= totalPages {
			break
		}
	}

	return items, nil
}

func collectParsedItems(data []map[string]any) []ListedCommunication {
	var out []ListedCommunication
	for _, raw := range data {
		if parsed, ok := ParseItem(raw); ok {
			out = append(out, parsed)
		}
	}

	return out
}

func (c *Client) fetchPage(ctx context.Context, auth *APIAuth, token string, q ListQuery, page int) ([]map[string]any, int, error) {
	params := listParams(q, page)
	res, err := c.call(ctx, "list", func() (*httpclient.Response, error) {
		return httpclient.Token(token).Header("On-behalf-Of", auth.OnBehalfOf).Header("tenantId", *auth.TenantID).
			Query(params).AcceptJSON().Timeout(30*time.Second).Get(ctx, c.baseURL+listPath)
	})
	if err != nil {
		return nil, 0, err
	}

	return decodeListBody(res.Status, res.Body)
}

func decodeListBody(status int, body []byte) ([]map[string]any, int, error) {
	var doc struct {
		Data []map[string]any `json:"data"`
		Page struct {
			TotalPages int `json:"totalPages"`
		} `json:"page"`
	}
	if err := json.Unmarshal(body, &doc); err != nil {
		return nil, 0, apiErr("list", &status, "invalid JSON")
	}

	return doc.Data, doc.Page.TotalPages, nil
}

// Open executes PUT /api/v1/processos/{proc}/comunicacoes/{id}, registering ciência.
func (c *Client) Open(ctx context.Context, auth *APIAuth, process, communication string) (OpenResult, error) {
	if auth.TenantID == nil {
		return OpenResult{}, apiErr("open", nil, "missing tenant")
	}
	token, err := c.token(ctx, auth, "open")
	if err != nil {
		return OpenResult{}, err
	}

	return c.openWithToken(ctx, auth, token, process, communication)
}

func (c *Client) openWithToken(ctx context.Context, auth *APIAuth, token, proc, comm string) (OpenResult, error) {
	res, err := c.callAllowStatus(ctx, "open", 422, func() (*httpclient.Response, error) {
		return httpclient.Token(token).Header("On-behalf-Of", auth.OnBehalfOf).Header("tenantId", *auth.TenantID).
			AcceptJSON().Timeout(30*time.Second).Put(ctx, c.baseURL+OpenPath(proc, comm))
	})
	if err != nil {
		return OpenResult{}, err
	}
	if res.Status == 422 {
		return OpenResult{AlreadyOpened: true}, nil
	}

	return decodeOpenedBody(res.Status, res.Body)
}

func decodeOpenedBody(status int, body []byte) (OpenResult, error) {
	var doc struct {
		Links           []string `json:"linksDocumentos"`
		AdditionalLinks []string `json:"linksDocumentosAdicionais"`
	}
	if err := json.Unmarshal(body, &doc); err != nil {
		return OpenResult{}, apiErr("open", &status, "invalid JSON")
	}
	if doc.Links == nil {
		doc.Links = []string{}
	}
	if doc.AdditionalLinks == nil {
		doc.AdditionalLinks = []string{}
	}

	return OpenResult{Content: &models.CommunicationContent{Links: doc.Links, AdditionalLinks: doc.AdditionalLinks}}, nil
}

// Whoami checks credentials and resolves the tenantId for the client CNPJ.
func (c *Client) Whoami(ctx context.Context, auth *APIAuth) (string, error) {
	token, err := c.token(ctx, auth, "whoami")
	if err != nil {
		return "", err
	}
	res, err := c.call(ctx, "whoami", func() (*httpclient.Response, error) {
		return httpclient.Token(token).Header("On-behalf-Of", auth.OnBehalfOf).
			AcceptJSON().Timeout(30*time.Second).Get(ctx, c.baseURL+whoamiPath)
	})
	if err != nil {
		return "", err
	}

	return decodeTenantBody(res.Status, res.Body, auth.CNPJ)
}

func decodeTenantBody(status int, body []byte, cnpj string) (string, error) {
	var doc map[string]any
	if err := json.Unmarshal(body, &doc); err != nil {
		return "", apiErr("whoami", &status, "invalid JSON")
	}
	tenant, ok := TenantFrom(doc, cnpj)
	if !ok {
		return "", apiErr("whoami", &status, "no tenant for the CNPJ")
	}

	return tenant, nil
}

// TenantFrom finds the tenantId matching cnpj inside /api/v1/eu perfis[].
func TenantFrom(body map[string]any, cnpj string) (string, bool) {
	profiles, _ := body["perfis"].([]any)
	for _, raw := range profiles {
		if tenant, ok := matchProfileTenant(raw, cnpj); ok {
			return tenant, true
		}
	}

	return "", false
}

func matchProfileTenant(raw any, cnpj string) (string, bool) {
	p, ok := raw.(map[string]any)
	if !ok {
		return "", false
	}
	doc, _ := p["documento"].(string)
	if onlyASCII(doc) != cnpj {
		return "", false
	}
	tenant, _ := p["tenantId"].(string)

	return tenant, tenant != ""
}

func (c *Client) token(ctx context.Context, auth *APIAuth, op string) (string, error) {
	form := url.Values{
		"grant_type":    {"client_credentials"},
		"client_id":     {auth.ClientID},
		"client_secret": {auth.ClientSecret},
	}
	res, err := c.sendThroughLimiter(ctx, op, func() (*httpclient.Response, error) {
		return httpclient.Form(form).AcceptJSON().Timeout(30*time.Second).Post(ctx, c.tokenURL)
	})
	if err != nil {
		return "", err
	}

	return extractAccessToken(op, res.Status, res.Body)
}

func extractAccessToken(op string, status int, body []byte) (string, error) {
	if status < 200 || status >= 300 {
		return "", apiErr(op, &status, "token refused")
	}
	var doc struct {
		AccessToken string `json:"access_token"`
	}
	if err := json.Unmarshal(body, &doc); err != nil || doc.AccessToken == "" {
		return "", apiErr(op, &status, "token: invalid JSON")
	}

	return doc.AccessToken, nil
}

func (c *Client) call(ctx context.Context, op string, send func() (*httpclient.Response, error)) (*httpclient.Response, error) {
	return c.callAllowStatus(ctx, op, 0, send)
}

func (c *Client) callAllowStatus(ctx context.Context, op string, allowStatus int, send func() (*httpclient.Response, error)) (*httpclient.Response, error) {
	for range maxRetries {
		res, err := c.sendThroughLimiter(ctx, op, send)
		if err != nil {
			return nil, err
		}
		if res.Status == 429 {
			continue
		}

		return checkHTTPStatus(op, allowStatus, res)
	}
	s := 429

	return nil, apiErr(op, &s, "rate limited")
}

func checkHTTPStatus(op string, allowStatus int, res *httpclient.Response) (*httpclient.Response, error) {
	if (res.Status >= 200 && res.Status < 300) || (allowStatus != 0 && res.Status == allowStatus) {
		return res, nil
	}
	s := res.Status

	return nil, apiErr(op, &s, "unexpected status")
}

func (c *Client) sendThroughLimiter(ctx context.Context, op string, send func() (*httpclient.Response, error)) (*httpclient.Response, error) {
	permit, err := c.limiter.Acquire(ctx)
	if err != nil {
		return nil, apiErr(op, nil, "connection failed")
	}
	res, err := send()
	if err != nil {
		permit.Record(0, nil)
		return nil, apiErr(op, nil, "connection failed")
	}
	permit.Record(res.Status, ratelimit.ParseRemaining(res.Header.Get("x-ratelimit-remaining")))

	return res, nil
}

func listParams(q ListQuery, page int) url.Values {
	return url.Values{
		"dataInicio":   {q.From.String() + "T00:00:00Z"},
		"dataFim":      {q.To.String() + "T23:59:59Z"},
		"statusCiente": {"A"},
		"page":         {strconv.Itoa(page)},
		"size":         {strconv.Itoa(pageSize)},
	}
}

func urlSegment(v string) string {
	var b strings.Builder
	for _, r := range v {
		if (r >= '0' && r <= '9') || (r >= 'a' && r <= 'z') || (r >= 'A' && r <= 'Z') || r == '-' {
			b.WriteRune(r)
		}
	}

	return b.String()
}

func onlyASCII(v string) string {
	var b strings.Builder
	for _, r := range v {
		if r >= '0' && r <= '9' {
			b.WriteRune(r)
		}
	}

	return b.String()
}

func apiErr(op string, status *int, reason string) error {
	return &APIError{Operation: op, HTTPStatus: status, Reason: reason}
}
