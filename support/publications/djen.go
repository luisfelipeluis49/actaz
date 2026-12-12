package publications

import (
	"bytes"
	"context"
	"encoding/json"
	"net/url"
	"strconv"
	"strings"
	"time"

	"go.laravel.com/httpclient"
)

// The DJEN connector over the public Comunica API (GET /api/v1/comunicacao,
// OpenAPI djen.yml v1.0.4; spike 0007 §1.2). Only targeted queries by OAB pair
// and CNJ number (#81 round 2 F1), every request through the process-wide
// limiter.
const (
	// DJENKey is the value stored in publications.source.
	DJENKey = "djen"
	// DJENBaseURL is the production API.
	DJENBaseURL = "https://comunicaapi.pje.jus.br/api/v1"
	// PageSize is "valores válidos: 5 e 100" (itensPorPagina).
	PageSize = 100
	// maxPages: OAB, text and CNJ searches are "limitadas em 10000 resultados".
	maxPages = 10000 / PageSize
	// maxRateLimited are the attempts per page when DJEN answers 429; the limiter
	// backs off before each retry.
	maxRateLimited = 3
)

// DJEN is the DJEN publication source.
type DJEN struct {
	baseURL string
	limiter *RateLimiter
}

// NewDJEN is the production connector, sharing the one process-wide limiter.
func NewDJEN(baseURL string) *DJEN { return NewDJENWithLimiter(baseURL, DJENLimiter()) }

// NewDJENWithLimiter is for tests, with a limiter on a fake clock.
func NewDJENWithLimiter(baseURL string, limiter *RateLimiter) *DJEN {
	return &DJEN{baseURL: strings.TrimRight(baseURL, "/"), limiter: limiter}
}

// Key is the source key.
func (d *DJEN) Key() string { return DJENKey }

// Fetch reads every page of the query.
func (d *DJEN) Fetch(ctx context.Context, q Query) (Fetched, error) {
	var fetched Fetched
	for page := 1; page <= maxPages; page++ {
		body, err := d.fetchPage(ctx, q, page, &fetched)
		if err != nil {
			return fetched, err
		}
		for _, item := range body.Items {
			if raw, ok := ParseItem(item); ok {
				fetched.Items = append(fetched.Items, raw)
			}
		}
		if len(body.Items) < PageSize || (page-1)*PageSize+len(body.Items) >= body.Count {
			break
		}
	}

	return fetched, nil
}

type pageBody struct {
	Items []map[string]any `json:"items"`
	Count int              `json:"count"`
}

func (d *DJEN) fetchPage(ctx context.Context, q Query, page int, fetched *Fetched) (pageBody, error) {
	for range maxRateLimited {
		status, body, err := d.attempt(ctx, q, page, fetched)
		if err != nil {
			return pageBody{}, sourceFail(q, nil, "connection failed")
		}
		if status == 429 {
			continue
		}
		fetched.HTTPStatus = &status

		return parsePage(q, status, body)
	}

	return pageBody{}, sourceFail(q, intPtr(429), "rate limited")
}

func parsePage(q Query, status int, body []byte) (pageBody, error) {
	if status < 200 || status > 299 {
		return pageBody{}, sourceFail(q, &status, "unexpected status")
	}
	out, err := decodePage(body)
	if err != nil {
		return pageBody{}, sourceFail(q, &status, "invalid JSON")
	}

	return out, nil
}

func sourceFail(q Query, status *int, reason string) error {
	return &SourceError{QueryKind: q.Kind(), HTTPStatus: status, Reason: reason}
}

func decodePage(body []byte) (pageBody, error) {
	var doc struct {
		Items []map[string]any `json:"items"`
		Count json.Number      `json:"count"`
	}
	decoder := json.NewDecoder(bytes.NewReader(body))
	decoder.UseNumber()
	if err := decoder.Decode(&doc); err != nil {
		return pageBody{}, err
	}
	count, _ := doc.Count.Int64()

	return pageBody{Items: doc.Items, Count: int(count)}, nil
}

// attempt sends one request through the limiter. Never return the client's
// error: its message may hold the URL (OAB/CNJ numbers).
func (d *DJEN) attempt(ctx context.Context, q Query, page int, fetched *Fetched) (int, []byte, error) {
	permit, err := d.limiter.Acquire(ctx)
	if err != nil {
		return 0, nil, err
	}
	res, err := httpclient.AcceptJSON().Timeout(30*time.Second).Query(queryParams(q, page)).Get(ctx, d.baseURL+"/comunicacao")
	fetched.Requests++
	if err != nil {
		permit.Record(0, nil)

		return 0, nil, err
	}
	permit.Record(res.Status, ParseRemaining(res.Header.Get("x-ratelimit-remaining")))

	return res.Status, res.Body, nil
}

func queryParams(q Query, page int) url.Values {
	v := url.Values{
		"dataDisponibilizacaoInicio": {q.From.String()},
		"dataDisponibilizacaoFim":    {q.To.String()},
		"pagina":                     {strconv.Itoa(page)},
		"itensPorPagina":             {strconv.Itoa(PageSize)},
	}
	if q.Digits != "" {
		v.Set("numeroProcesso", q.Digits)
	} else {
		v.Set("numeroOab", q.Number)
		v.Set("ufOab", q.State)
	}

	return v
}

func intPtr(n int) *int { return &n }
