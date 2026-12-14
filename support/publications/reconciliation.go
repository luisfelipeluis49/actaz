package publications

import (
	"context"
	"errors"
	"fmt"
	"io"
	"maps"
	"net/http"
	"slices"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/httpclient"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/oab"
)

const cadernoQueryKind = "caderno"

// CadernoSource provides daily DJEN caderno metadata and ZIP streams.
type CadernoSource interface {
	Metadata(ctx context.Context, tribunal string, day date.Date) (CadernoMeta, error)
	Download(ctx context.Context, meta CadernoMeta) (io.ReadCloser, error)
}

// DJENCadernoSource fetches cadernos from the DJEN API through RateLimiter.
type DJENCadernoSource struct {
	baseURL string
	limiter *RateLimiter
}

// NewDJENCadernoSource creates a DJENCadernoSource sharing limiter.
func NewDJENCadernoSource(baseURL string, limiter *RateLimiter) *DJENCadernoSource {
	return &DJENCadernoSource{baseURL: strings.TrimRight(baseURL, "/"), limiter: limiter}
}

// Metadata fetches GET /caderno/{tribunal}/{date}/D through the rate limiter.
func (s *DJENCadernoSource) Metadata(ctx context.Context, tribunal string, day date.Date) (CadernoMeta, error) {
	permit, err := s.limiter.Acquire(ctx)
	if err != nil {
		return CadernoMeta{}, cadernoErr(nil, "rate limiter aborted")
	}
	res, err := httpclient.AcceptJSON().Timeout(30*time.Second).Get(ctx, fmt.Sprintf("%s/caderno/%s/%s/D", s.baseURL, tribunal, day))
	if err != nil {
		permit.Record(0, nil)
		return CadernoMeta{}, cadernoErr(nil, "connection failed")
	}
	status := res.Status
	permit.Record(status, ParseRemaining(res.Header.Get("x-ratelimit-remaining")))
	if status < 200 || status > 299 {
		return CadernoMeta{}, cadernoErr(&status, "unexpected status")
	}

	return ParseCadernoMeta(res.Body), nil
}

// Download streams the presigned ZIP body; the URL never reaches logs or errors.
func (s *DJENCadernoSource) Download(ctx context.Context, meta CadernoMeta) (io.ReadCloser, error) {
	if meta.URL == nil {
		return nil, cadernoErr(nil, "no file")
	}
	resp, err := httpclient.Timeout(120*time.Second).Stream(ctx, http.MethodGet, *meta.URL)
	if err != nil {
		return nil, cadernoErr(nil, "download failed")
	}
	if resp.StatusCode < 200 || resp.StatusCode > 299 {
		_ = resp.Body.Close()
		status := resp.StatusCode
		return nil, cadernoErr(&status, "download failed")
	}

	return resp.Body, nil
}

func cadernoErr(status *int, reason string) error {
	return &SourceError{QueryKind: cadernoQueryKind, HTTPStatus: status, Reason: reason}
}

// FakeCadernoSource serves in-memory cadernos per tribunal for tests.
type FakeCadernoSource struct {
	files map[string]fakeCadernoFile
}

type fakeCadernoFile struct {
	meta CadernoMeta
	zip  []byte
}

// NewFakeCadernoSource returns an empty FakeCadernoSource.
func NewFakeCadernoSource() *FakeCadernoSource {
	return &FakeCadernoSource{files: map[string]fakeCadernoFile{}}
}

// WithFile registers a tribunal's synthetic ZIP and claimed SHA-256.
func (f *FakeCadernoSource) WithFile(tribunal string, zip []byte, total uint64, sha string) *FakeCadernoSource {
	size := uint64(len(zip))
	u := fmt.Sprintf("https://example.invalid/%s.zip", tribunal)
	meta := CadernoMeta{
		Status: "Processado", Version: 1, Total: total, SizeBytes: &size, SHA256: &sha, URL: &u,
	}
	f.files[tribunal] = fakeCadernoFile{meta: meta, zip: zip}

	return f
}

// Metadata returns the registered metadata or an empty-day response.
func (f *FakeCadernoSource) Metadata(_ context.Context, tribunal string, _ date.Date) (CadernoMeta, error) {
	if entry, ok := f.files[tribunal]; ok {
		return entry.meta, nil
	}

	return CadernoMeta{Status: "Sem comunicações", Version: 1}, nil
}

// Download streams the registered ZIP bytes in chunks.
func (f *FakeCadernoSource) Download(_ context.Context, meta CadernoMeta) (io.ReadCloser, error) {
	for _, entry := range f.files {
		if entry.meta.URL != nil && meta.URL != nil && *entry.meta.URL == *meta.URL {
			pr, pw := io.Pipe()
			go writeChunks(pw, entry.zip)
			return pr, nil
		}
	}

	return nil, cadernoErr(intPtr(404), "no file")
}

func writeChunks(pw *io.PipeWriter, data []byte) {
	for i := 0; i < len(data); i += 1000 {
		if _, err := pw.Write(data[i:min(i+1000, len(data))]); err != nil {
			_ = pw.CloseWithError(err)
			return
		}
	}
	_ = pw.Close()
}

type oabPair struct{ number, state string }

// FirmKeys holds a firm's matching keys in memory so 200k items never cost a query each.
type FirmKeys struct {
	FirmID     int64
	CaseDigits map[string]bool
	OABPairs   map[oabPair]bool
}

// LoadFirmKeys loads all case CNJ digits (including sealed) and active OAB pairs.
func LoadFirmKeys(ctx context.Context, firmID int64) (FirmKeys, error) {
	cases, err := model.Query[models.LegalCase]().WhereEq("firm_id", firmID).Get(ctx)
	if err != nil {
		return FirmKeys{}, err
	}
	pairs, err := models.ActiveOABPairs(ctx, firmID)
	if err != nil {
		return FirmKeys{}, err
	}

	return buildFirmKeys(firmID, cases, pairs), nil
}

func buildFirmKeys(firmID int64, cases []models.LegalCase, pairs []models.MemberOABRegistration) FirmKeys {
	fk := FirmKeys{FirmID: firmID, CaseDigits: map[string]bool{}, OABPairs: map[oabPair]bool{}}
	for i := range cases {
		if d := caseDigits(&cases[i]); d != "" {
			fk.CaseDigits[d] = true
		}
	}
	for _, p := range pairs {
		fk.OABPairs[oabPair{p.Number, p.State}] = true
	}

	return fk
}

func (k FirmKeys) matches(item map[string]any) (matched, byCNJ bool) {
	num := str(text(item, "numero_processo"))
	if num == "" {
		num = str(text(item, "numeroprocessocommascara"))
	}
	if d := onlyDigits(num); len(d) == 20 && k.CaseDigits[d] {
		return true, true
	}
	for _, entry := range list(item, "destinatarioadvogados") {
		lawyer, _ := entry["advogado"].(map[string]any)
		n := oab.NormalizeNumber(str(text(lawyer, "numero_oab")))
		s := oab.NormalizeSection(str(text(lawyer, "uf_oab")))
		if n != "" && s != "" && k.OABPairs[oabPair{n, s}] {
			return true, false
		}
	}

	return false, false
}

type firmMatches struct {
	items        []Raw
	byCNJ, byOAB int
}

type scanOutcome struct {
	meta         *CadernoMeta
	status       string
	itemsScanned uint64
	bytes        uint64
	hashOK       *bool
	errReason    *string
	matches      []firmMatches
}

// ReconciliationSummary totals one ReconcileAll run.
type ReconciliationSummary struct {
	Tribunals int
	Runs      int
	Missed    int
}

// TribunalsByFirm maps DJEN tribunal acronyms to firm IDs with active cases.
func TribunalsByFirm(ctx context.Context) (map[string][]int64, error) {
	firms, err := model.Query[models.Firm]().OrderBy("id").Get(ctx)
	if err != nil {
		return nil, err
	}
	out := map[string][]int64{}
	for _, firm := range firms {
		if err := addFirmTribunals(ctx, firm.ID, out); err != nil {
			return nil, err
		}
	}

	return out, nil
}

func addFirmTribunals(ctx context.Context, firmID int64, out map[string][]int64) error {
	cases, err := model.Query[models.LegalCase]().WhereEq("firm_id", firmID).WhereEq("status", "active").Get(ctx)
	if err != nil {
		return err
	}
	seen := map[string]bool{}
	for i := range cases {
		if acronym, _, ok := caseAcronym(&cases[i]); ok && !seen[acronym] {
			seen[acronym] = true
			out[acronym] = append(out[acronym], firmID)
		}
	}

	return nil
}

// ReconcileAll reconciles day's cadernos for every tribunal where a firm has active cases.
func ReconcileAll(ctx context.Context, source CadernoSource, day date.Date) (ReconciliationSummary, error) {
	byFirm, err := TribunalsByFirm(ctx)
	if err != nil {
		return ReconciliationSummary{}, err
	}
	var summary ReconciliationSummary
	for _, tribunal := range slices.Sorted(maps.Keys(byFirm)) {
		summary.Tribunals++
		runs, err := ReconcileTribunal(ctx, source, tribunal, day, byFirm[tribunal])
		if err != nil {
			return summary, err
		}
		summary.Runs += len(runs)
		for _, r := range runs {
			summary.Missed += r.ItemsMissed
		}
	}

	return summary, nil
}

// ReconcileTribunal downloads and scans one tribunal's caderno once for all
// firmIDs, writing one CadernoRun audit row per firm.
func ReconcileTribunal(ctx context.Context, source CadernoSource, tribunal string, day date.Date, firmIDs []int64) ([]models.CadernoRun, error) {
	startedAt, startClock := time.Now().UTC(), time.Now()
	keys, err := loadAllFirmKeys(ctx, firmIDs)
	if err != nil {
		return nil, err
	}
	outcome := scanTribunal(ctx, source, tribunal, day, keys)

	return persistCadernoRuns(ctx, tribunal, day, startedAt, time.Since(startClock).Milliseconds(), keys, outcome)
}

func loadAllFirmKeys(ctx context.Context, firmIDs []int64) ([]FirmKeys, error) {
	keys := make([]FirmKeys, 0, len(firmIDs))
	for _, id := range firmIDs {
		fk, err := LoadFirmKeys(ctx, id)
		if err != nil {
			return nil, err
		}
		keys = append(keys, fk)
	}

	return keys, nil
}

func persistCadernoRuns(ctx context.Context, tribunal string, day date.Date, startedAt time.Time, durationMS int64, keys []FirmKeys, outcome scanOutcome) ([]models.CadernoRun, error) {
	runs := make([]models.CadernoRun, 0, len(keys))
	for i, fk := range keys {
		run, err := persistOneCadernoRun(ctx, tribunal, day, startedAt, durationMS, fk, outcome, i)
		if err != nil {
			return nil, err
		}
		runs = append(runs, run)
	}

	return runs, nil
}

func persistOneCadernoRun(ctx context.Context, tribunal string, day date.Date, startedAt time.Time, durationMS int64, fk FirmKeys, outcome scanOutcome, idx int) (models.CadernoRun, error) {
	var m firmMatches
	if idx < len(outcome.matches) {
		m = outcome.matches[idx]
	}
	already, missed, err := importMissed(ctx, fk.FirmID, outcome.status, m.items)
	if err != nil {
		return models.CadernoRun{}, err
	}
	row := buildCadernoRunRow(fk.FirmID, tribunal, day, startedAt, durationMS, m, already, missed, outcome)

	return row, model.Create(ctx, &row)
}

func importMissed(ctx context.Context, firmID int64, status string, items []Raw) (already, missed int, err error) {
	if status != models.CadernoRunOK || len(items) == 0 {
		return 0, 0, nil
	}
	already, fresh, err := splitExisting(ctx, firmID, items)
	if err != nil {
		return 0, 0, err
	}
	missed, err = ImportItems(ctx, DJENKey, firmID, fresh)

	return already, missed, err
}

func buildCadernoRunRow(firmID int64, tribunal string, day date.Date, startedAt time.Time, durationMS int64, m firmMatches, already, missed int, outcome scanOutcome) models.CadernoRun {
	now := time.Now().UTC()
	var version *int
	if outcome.meta != nil {
		v := outcome.meta.Version
		version = &v
	}

	return models.CadernoRun{
		FirmID: firmID, Tribunal: tribunal, CadernoDate: day, CadernoVersion: version, Status: outcome.status,
		ItemsScanned: int64(outcome.itemsScanned), ItemsMatched: len(m.items), MatchedByCNJ: m.byCNJ, MatchedByOAB: m.byOAB,
		ItemsAlreadyImported: already, ItemsMissed: missed, Bytes: int64(outcome.bytes), DurationMS: durationMS,
		HashOK: outcome.hashOK, Error: outcome.errReason, StartedAt: startedAt, FinishedAt: &now,
	}
}

func scanTribunal(ctx context.Context, source CadernoSource, tribunal string, day date.Date, keys []FirmKeys) scanOutcome {
	meta, err := source.Metadata(ctx, tribunal, day)
	if err != nil {
		return failedOutcome(nil, models.CadernoRunFailed, errReason(err))
	}
	if !meta.HasFile() {
		return scanOutcome{meta: &meta, status: models.CadernoRunEmpty}
	}
	rc, err := source.Download(ctx, meta)
	if err != nil {
		return failedOutcome(&meta, models.CadernoRunFailed, errReason(err))
	}
	defer func() { _ = rc.Close() }()

	return scanAndVerify(rc, &meta, keys)
}

func scanAndVerify(rc io.Reader, meta *CadernoMeta, keys []FirmKeys) scanOutcome {
	matches := make([]firmMatches, len(keys))
	stats, err := ScanCaderno(rc, func(item map[string]any) { collectMatches(item, keys, matches) })
	if err != nil {
		return failedOutcome(meta, models.CadernoRunFailed, err.Error())
	}
	hashOK := meta.SHA256 != nil && *meta.SHA256 == stats.SHA256
	if !hashOK {
		f := false
		msg := "SHA-256 mismatch"
		return scanOutcome{meta: meta, status: models.CadernoRunHashMismatch, itemsScanned: stats.Items, bytes: stats.Bytes, hashOK: &f, errReason: &msg}
	}
	ok := true

	return scanOutcome{meta: meta, status: models.CadernoRunOK, itemsScanned: stats.Items, bytes: stats.Bytes, hashOK: &ok, matches: matches}
}

func collectMatches(item map[string]any, keys []FirmKeys, matches []firmMatches) {
	var parsed *Raw
	for i, fk := range keys {
		if collectFirmMatch(item, fk, &matches[i], &parsed) {
			return
		}
	}
}

func collectFirmMatch(item map[string]any, fk FirmKeys, out *firmMatches, parsed **Raw) bool {
	matched, byCNJ := fk.matches(item)
	if !matched {
		return false
	}
	if *parsed == nil {
		raw, ok := ParseItem(item)
		if !ok {
			return true
		}
		*parsed = &raw
	}
	recordMatch(out, **parsed, byCNJ)

	return false
}

func recordMatch(m *firmMatches, raw Raw, byCNJ bool) {
	if byCNJ {
		m.byCNJ++
	} else {
		m.byOAB++
	}
	m.items = append(m.items, raw)
}

func failedOutcome(meta *CadernoMeta, status, reason string) scanOutcome {
	return scanOutcome{meta: meta, status: status, errReason: &reason}
}

func errReason(err error) string {
	var se *SourceError
	if errors.As(err, &se) {
		return se.Reason
	}

	return "failed"
}

func splitExisting(ctx context.Context, firmID int64, items []Raw) (int, []Raw, error) {
	existing, seen, fresh := 0, map[string]bool{}, []Raw{}
	for _, item := range items {
		if seen[item.SourceID] {
			continue
		}
		seen[item.SourceID] = true
		ok, err := publicationExists(ctx, firmID, item.SourceID)
		if err != nil {
			return 0, nil, err
		}
		if ok {
			existing++
		} else {
			fresh = append(fresh, item)
		}
	}

	return existing, fresh, nil
}

func publicationExists(ctx context.Context, firmID int64, sourceID string) (bool, error) {
	return model.Query[models.Publication]().WhereEq("firm_id", firmID).WhereEq("source", DJENKey).WhereEq("source_id", sourceID).Exists(ctx)
}
