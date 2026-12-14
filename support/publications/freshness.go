package publications

import (
	"context"
	"encoding/json"
	"maps"
	"slices"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/httpclient"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tribunals"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

const (
	// maxCountedDays caps the walk in BusinessDaysWithoutBatch: a tribunal this
	// far behind is flagged anyway, and the walk stays bounded.
	maxCountedDays     = 60
	freshnessQueryKind = "tribunal_list"
)

// TribunalStatus is one tribunal of DJEN's list.
type TribunalStatus struct {
	Acronym    string
	Name       string
	State      *string
	LastSentOn *date.Date
}

// StaleTribunal is a tribunal of the user's active cases that looks stale (#90).
type StaleTribunal struct {
	Acronym                  string     `json:"acronym"`
	Name                     string     `json:"name"`
	LastSentOn               *date.Date `json:"last_sent_on"`
	BusinessDaysWithoutBatch *int       `json:"business_days_without_batch"`
	ActiveCases              int        `json:"active_cases"`
}

// FetchStatuses fetches DJEN's tribunal list through the process-wide limiter
// (ADR 0013 decision 2). Errors never include the URL or response body.
func FetchStatuses(ctx context.Context, baseURL string, limiter *RateLimiter) ([]TribunalStatus, error) {
	permit, err := limiter.Acquire(ctx)
	if err != nil {
		return nil, &SourceError{QueryKind: freshnessQueryKind, Reason: "rate limiter aborted"}
	}
	res, err := httpclient.AcceptJSON().Timeout(30*time.Second).Get(ctx, strings.TrimRight(baseURL, "/")+"/comunicacao/tribunal")
	if err != nil {
		permit.Record(0, nil)

		return nil, &SourceError{QueryKind: freshnessQueryKind, Reason: "connection failed"}
	}

	return handleStatusesResponse(permit, res)
}

func handleStatusesResponse(permit *Permit, res *httpclient.Response) ([]TribunalStatus, error) {
	status := res.Status
	permit.Record(status, ParseRemaining(res.Header.Get("x-ratelimit-remaining")))
	if status < 200 || status > 299 {
		return nil, &SourceError{QueryKind: freshnessQueryKind, HTTPStatus: &status, Reason: "unexpected status"}
	}
	out, err := ParseStatuses(res.Body)
	if err != nil {
		return nil, &SourceError{QueryKind: freshnessQueryKind, HTTPStatus: &status, Reason: "invalid JSON"}
	}

	return out, nil
}

type tribunalGroupRaw struct {
	UF           string           `json:"uf"`
	Instituicoes []institutionRaw `json:"instituicoes"`
}

type institutionRaw struct {
	Sigla           string `json:"sigla"`
	Nome            string `json:"nome"`
	DataUltimoEnvio string `json:"dataUltimoEnvio"`
}

// ParseStatuses parses DJEN's tribunal list, deduplicating tribunals listed
// under several states and keeping the latest batch date.
func ParseStatuses(body []byte) ([]TribunalStatus, error) {
	var groups []tribunalGroupRaw
	if err := json.Unmarshal(body, &groups); err != nil {
		return nil, err
	}
	byAcronym := map[string]TribunalStatus{}
	for _, g := range groups {
		mergeGroup(byAcronym, g)
	}

	return sortedStatuses(byAcronym), nil
}

func mergeGroup(byAcronym map[string]TribunalStatus, g tribunalGroupRaw) {
	state := parseUF(g.UF)
	for _, inst := range g.Instituicoes {
		st, ok := parseInstitution(inst, state)
		if !ok {
			continue
		}
		mergeStatus(byAcronym, st)
	}
}

func parseInstitution(inst institutionRaw, state *string) (TribunalStatus, bool) {
	acronym := strings.TrimSpace(inst.Sigla)
	if acronym == "" {
		return TribunalStatus{}, false
	}
	name := inst.Nome
	if name == "" {
		name = acronym
	}

	return TribunalStatus{
		Acronym: takeRunes(acronym, 20), Name: takeRunes(name, 255),
		State: state, LastSentOn: parseBRDate(inst.DataUltimoEnvio),
	}, true
}

func mergeStatus(byAcronym map[string]TribunalStatus, st TribunalStatus) {
	existing, ok := byAcronym[st.Acronym]
	if !ok {
		byAcronym[st.Acronym] = st

		return
	}
	if st.LastSentOn != nil && (existing.LastSentOn == nil || st.LastSentOn.After(*existing.LastSentOn)) {
		existing.LastSentOn = st.LastSentOn
		byAcronym[st.Acronym] = existing
	}
}

func sortedStatuses(byAcronym map[string]TribunalStatus) []TribunalStatus {
	acronyms := slices.Sorted(maps.Keys(byAcronym))
	out := make([]TribunalStatus, 0, len(acronyms))
	for _, key := range acronyms {
		out = append(out, byAcronym[key])
	}

	return out
}

func parseUF(uf string) *string {
	trimmed := strings.ToUpper(strings.TrimSpace(uf))
	if len(trimmed) != 2 {
		return nil
	}

	return &trimmed
}

func takeRunes(s string, maxLen int) string {
	r := []rune(s)
	if len(r) <= maxLen {
		return s
	}

	return string(r[:maxLen])
}

func parseBRDate(value string) *date.Date {
	parts := strings.Split(strings.TrimSpace(value), "/")
	if len(parts) != 3 || len(parts[0]) != 2 || len(parts[1]) != 2 || len(parts[2]) != 4 {
		return nil
	}
	d, err := date.Parse(parts[2] + "-" + parts[1] + "-" + parts[0])
	if err != nil {
		return nil
	}

	return &d
}

// StoreStatuses upserts DJEN's tribunal list into djen_tribunals.
func StoreStatuses(ctx context.Context, statuses []TribunalStatus, checkedAt time.Time) (int, error) {
	for _, st := range statuses {
		if err := upsertTribunal(ctx, st, checkedAt); err != nil {
			return 0, err
		}
	}

	return len(statuses), nil
}

func upsertTribunal(ctx context.Context, st TribunalStatus, checkedAt time.Time) error {
	rows, err := model.Query[models.DjenTribunal]().WhereEq("acronym", st.Acronym).Limit(1).Get(ctx)
	if err != nil {
		return err
	}
	if len(rows) > 0 {
		return model.Update(ctx, &rows[0], db.Values{
			"name": st.Name, "state": st.State, "last_sent_on": st.LastSentOn, "checked_at": checkedAt,
		})
	}
	row := models.DjenTribunal{
		Acronym: st.Acronym, Name: st.Name, State: st.State, LastSentOn: st.LastSentOn, CheckedAt: checkedAt,
	}

	return model.Create(ctx, &row)
}

// StaleTribunalsToday returns stale tribunals for today in America/Sao_Paulo.
func StaleTribunalsToday(ctx context.Context, userID, firmID int64, threshold int) ([]StaleTribunal, error) {
	if threshold < 1 {
		threshold = 1
	}
	today := date.Of(date.Now(ctx).In(zone.Location))

	return StaleTribunals(ctx, userID, firmID, today, threshold)
}

type courtCount struct {
	court courtref.Ref
	cases int
}

// StaleTribunals lists tribunals of the active cases userID may see (sealed
// cases, #28) that had no batch for threshold business days. Empty until the
// first check stores DJEN's list.
func StaleTribunals(ctx context.Context, userID, firmID int64, today date.Date, threshold int) ([]StaleTribunal, error) {
	n, err := model.Query[models.DjenTribunal]().Count(ctx)
	if err != nil || n == 0 {
		return []StaleTribunal{}, err
	}
	courts, err := activeCaseTribunals(ctx, userID, firmID)
	if err != nil || len(courts) == 0 {
		return []StaleTribunal{}, err
	}

	return checkStaleCourts(ctx, firmID, today, threshold, courts)
}

func activeCaseTribunals(ctx context.Context, userID, firmID int64) (map[string]courtCount, error) {
	viewer, err := legalcase.ViewerFor(ctx, userID, firmID)
	if err != nil || viewer.FirmID == 0 {
		return nil, err
	}
	sql, args := viewer.VisibleCaseIDs(ctx)
	cases, err := model.Query[models.LegalCase]().WhereEq("firm_id", firmID).WhereEq("status", "active").
		WhereRaw("id IN ("+sql+")", args...).Get(ctx)
	if err != nil {
		return nil, err
	}

	return countByAcronym(cases), nil
}

func countByAcronym(cases []models.LegalCase) map[string]courtCount {
	courts := map[string]courtCount{}
	for i := range cases {
		acronym, court, ok := caseAcronym(&cases[i])
		if !ok {
			continue
		}
		entry := courts[acronym]
		entry.court = court
		entry.cases++
		courts[acronym] = entry
	}

	return courts
}

func caseAcronym(c *models.LegalCase) (string, courtref.Ref, bool) {
	number := legalcase.TextOf(c).CaseNumber
	if number == nil {
		return "", courtref.Ref{}, false
	}
	parsed, ok := courtref.Parse(*number)
	if !ok {
		return "", courtref.Ref{}, false
	}
	court := courtref.Ref{Segment: parsed.Segment, Tribunal: parsed.Tribunal}
	acronym, ok := tribunals.DJENAcronym(court)

	return acronym, court, ok
}

func checkStaleCourts(ctx context.Context, firmID int64, today date.Date, threshold int, courts map[string]courtCount) ([]StaleTribunal, error) {
	stale := []StaleTribunal{}
	for _, acronym := range slices.Sorted(maps.Keys(courts)) {
		item, ok, err := staleForCourt(ctx, firmID, today, threshold, acronym, courts[acronym])
		if err != nil {
			return nil, err
		}
		if ok {
			stale = append(stale, item)
		}
	}

	return stale, nil
}

func staleForCourt(ctx context.Context, firmID int64, today date.Date, threshold int, acronym string, cc courtCount) (StaleTribunal, bool, error) {
	rows, err := model.Query[models.DjenTribunal]().WhereEq("acronym", acronym).Limit(1).Get(ctx)
	if err != nil {
		return StaleTribunal{}, false, err
	}
	if len(rows) == 0 {
		return StaleTribunal{Acronym: acronym, Name: acronym, ActiveCases: cc.cases}, true, nil
	}
	if rows[0].LastSentOn == nil {
		return StaleTribunal{}, false, nil
	}
	days, err := BusinessDaysWithoutBatch(ctx, firmID, cc.court, *rows[0].LastSentOn, today)
	if err != nil || days < threshold {
		return StaleTribunal{}, false, err
	}

	return StaleTribunal{
		Acronym: acronym, Name: rows[0].Name, LastSentOn: rows[0].LastSentOn, BusinessDaysWithoutBatch: &days, ActiveCases: cc.cases,
	}, true, nil
}

// BusinessDaysWithoutBatch counts business days strictly between lastSentOn
// and today using the firm's court calendar (#25).
func BusinessDaysWithoutBatch(ctx context.Context, firmID int64, court courtref.Ref, lastSentOn, today date.Date) (int, error) {
	cal, err := deadlinecalc.CalendarFor(ctx, firmID, deadlines.Request{Court: court, TriggerDate: lastSentOn})
	if err != nil {
		return 0, err
	}
	count := 0
	for day := lastSentOn.AddDays(1); day.Before(today) && count < maxCountedDays; day = day.AddDays(1) {
		if !deadlines.IsExcluded(cal, court, day) {
			count++
		}
	}

	return count, nil
}
