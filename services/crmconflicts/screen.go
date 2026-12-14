package crmconflicts

import (
	"context"
	"errors"
	"strconv"
	"time"

	"github.com/jackc/pgx/v5/pgconn"
	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

const (
	pageSize        int64 = 128
	maxComparisons        = 100_000
	maxDocuments          = 20_000
	maxVisibleCases       = 100_000
	maxMatches            = 10_000
	timeLimit             = 2 * time.Second
)

// Messages shown on conflict blocks or incomplete checks.
const (
	BlockMessage      = "Conversão bloqueada por possível conflito de interesses."
	IncompleteMessage = "Verificação de conflitos não concluída."
)

// VisibleHit is one disclosed conflict hit on a screening report.
type VisibleHit struct {
	Kind    *MatchKind `json:"kind"`
	Source  string     `json:"source"`
	Name    string     `json:"name"`
	CaseID  *int64     `json:"case_id"`
	Cleared bool       `json:"cleared"`
}

// Report is the conflict-screening result returned on blocks and checks.
type Report struct {
	Hits                  []VisibleHit   `json:"hits"`
	Snapshot              string         `json:"snapshot"`
	Unresolved            bool           `json:"unresolved"`
	SimilarNamesAvailable bool           `json:"similar_names_available"`
	CanClear              bool           `json:"can_clear"`
	Message               *string        `json:"message"`
	SealedDisclosures     map[int64]bool `json:"-"`
}

// Screening holds the report and its internal hit fingerprints.
type Screening struct {
	Report       Report
	Fingerprints []string
}

// Screen runs the firm-scoped conflict check for opportunity and audits it.
func Screen(ctx context.Context, opp models.Opportunity, actorUserID int64, redactSealed bool) (Screening, error) {
	deadline := time.Now().Add(timeLimit)
	screening, meta, completed, err := runGuarded(ctx, opp, redactSealed, deadline)
	if err != nil {
		return Screening{}, err
	}
	if !completed {
		screening, meta = incompleteScreening()
	}
	if err := Log(ctx, opp, actorUserID, "opportunity.conflict_checked", meta); err != nil {
		return Screening{}, err
	}
	return screening, nil
}

// Log records a conflict-check audit entry for opportunity.
func Log(ctx context.Context, opp models.Opportunity, actorUserID int64, action string, metadata map[string]any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &opp.FirmID, UserID: &actorUserID, Action: action,
		SubjectType: "Opportunity", SubjectID: &opp.ID, Metadata: metadata,
	})
	return err
}

func incompleteScreening() (Screening, map[string]any) {
	msg := IncompleteMessage
	return Screening{
		Report: Report{Hits: []VisibleHit{}, Unresolved: true, Message: &msg, SealedDisclosures: map[int64]bool{}},
	}, map[string]any{"completed": false}
}

func runGuarded(ctx context.Context, opp models.Opportunity, redactSealed bool, deadline time.Time) (Screening, map[string]any, bool, error) {
	var screening Screening
	var meta map[string]any
	var completed bool
	err := db.Transaction(ctx, func(ctx context.Context) error {
		var err error
		screening, meta, completed, err = runInTx(ctx, opp, redactSealed, deadline)
		return err
	})
	if isTimeoutOrLock(err) {
		return Screening{}, nil, false, nil
	}
	return screening, meta, completed, err
}

func runInTx(ctx context.Context, opp models.Opportunity, redactSealed bool, deadline time.Time) (Screening, map[string]any, bool, error) {
	prev, err := db.SelectOne[string](ctx, "SHOW statement_timeout")
	if err != nil {
		return Screening{}, nil, false, err
	}
	screening, meta, completed, err := runScreening(ctx, opp, redactSealed, deadline)
	if err != nil {
		return Screening{}, nil, false, err
	}
	if _, err := db.Exec(ctx, "SELECT set_config('statement_timeout', ?, true)", prev); err != nil {
		return Screening{}, nil, false, err
	}
	return screening, meta, completed && !time.Now().After(deadline), nil
}

func isTimeoutOrLock(err error) bool {
	var pgErr *pgconn.PgError
	if errors.As(err, &pgErr) {
		return pgErr.Code == "57014" || pgErr.Code == "55P03"
	}
	return false
}

func setDeadline(ctx context.Context, deadline time.Time) error {
	ms := max(time.Until(deadline).Milliseconds(), 1)
	_, err := db.Exec(ctx, "SELECT set_config('statement_timeout', ?, true)", strconv.FormatInt(ms, 10)+"ms")
	return err
}

type partyKey struct {
	ID            int64   `db:"id"`
	NameKey       string  `db:"name_key"`
	DocumentIndex *string `db:"document_index"`
}

type screenState struct {
	opp     models.Opportunity
	enc     *crypt.Encrypter
	keys    [][]byte
	viewer  legalcase.Viewer
	visible map[int64]bool
	similar bool
	parties []partyKey
	ownKey  string
	ownIdx  map[string]string
	fuzzy   map[string]FuzzyName
	matched []matchedCandidate
	budget  budget
	redact  bool
}

type budget struct {
	candidates  int64
	documents   int
	comparisons int
	matches     int
	deadline    time.Time
}

func runScreening(ctx context.Context, opp models.Opportunity, redactSealed bool, deadline time.Time) (Screening, map[string]any, bool, error) {
	st, ok, err := initScreen(ctx, opp, redactSealed, deadline)
	if err != nil || !ok {
		return Screening{}, nil, ok, err
	}
	if ok, err := st.scanSources(ctx); err != nil || !ok {
		return Screening{}, nil, ok, err
	}
	return st.finalize(ctx)
}

func initScreen(ctx context.Context, opp models.Opportunity, redactSealed bool, deadline time.Time) (*screenState, bool, error) {
	if err := setDeadline(ctx, deadline); err != nil {
		return nil, false, err
	}
	viewer, ok := legalcase.ViewerOf(ctx)
	if !ok {
		return nil, false, nil
	}
	visible, ok, err := loadVisibleCases(ctx, viewer)
	if err != nil || !ok {
		return nil, ok, err
	}
	parties, ok, err := loadParties(ctx, opp, maxCandidates(ctx))
	if err != nil || !ok {
		return nil, ok, err
	}
	return buildState(ctx, opp, viewer, visible, parties, maxCandidates(ctx), redactSealed, deadline)
}

func maxCandidates(ctx context.Context) int64 {
	return int64(min(max(services.From(ctx).Settings.CRMConflicts.MaxCandidates, 1), 10_000))
}

func loadVisibleCases(ctx context.Context, viewer legalcase.Viewer) (map[int64]bool, bool, error) {
	sqlStr, args := viewer.VisibleCaseIDs(ctx)
	ids, err := db.Select[int64](ctx, sqlStr+" LIMIT ?", append(args, maxVisibleCases+1)...)
	if err != nil || len(ids) > maxVisibleCases {
		return nil, false, err
	}
	set := make(map[int64]bool, len(ids))
	for _, id := range ids {
		set[id] = true
	}
	return set, true, nil
}

func loadParties(ctx context.Context, opp models.Opportunity, maxCand int64) ([]partyKey, bool, error) {
	rows, err := db.Select[partyKey](ctx, `SELECT id, name_key, document_index FROM opportunity_opposing_parties
		WHERE firm_id = ? AND opportunity_id = ? ORDER BY id LIMIT ?`, opp.FirmID, opp.ID, maxCand+1)
	if err != nil || int64(len(rows)) > maxCand {
		return nil, false, err
	}
	return rows, true, nil
}

func buildState(ctx context.Context, opp models.Opportunity, viewer legalcase.Viewer, visible map[int64]bool, parties []partyKey, maxCand int64, redact bool, deadline time.Time) (*screenState, bool, error) {
	enc, ownName, similar, err := loadScreenContext(ctx, opp)
	if err != nil {
		return nil, false, err
	}
	b := budget{candidates: maxCand, documents: maxDocuments, comparisons: maxComparisons, matches: maxMatches, deadline: deadline}
	ownDocs, ok, err := contactDocuments(ctx, opp.FirmID, []int64{opp.ContactID}, &b)
	if err != nil || !ok {
		return nil, ok, err
	}
	st := &screenState{
		opp: opp, enc: enc, keys: enc.Keys(), viewer: viewer, visible: visible, similar: similar, parties: parties,
		ownKey: NormalizeName(ownName), ownIdx: docIndexes(enc.Keys(), opp.FirmID, ownDocs[opp.ContactID]),
		fuzzy: map[string]FuzzyName{}, budget: b, redact: redact,
	}
	st.initFuzzyKeys(parties)
	return st, true, nil
}

func loadScreenContext(ctx context.Context, opp models.Opportunity) (*crypt.Encrypter, string, bool, error) {
	enc, err := crypt.From(ctx)
	if err != nil {
		return nil, "", false, err
	}
	similar, err := db.SelectOne[bool](ctx, "SELECT to_regprocedure('crm_conflict_similarity(text,text)') IS NOT NULL")
	if err != nil {
		return nil, "", false, err
	}
	ownName, err := db.SelectOne[string](ctx, "SELECT name FROM contacts WHERE firm_id = ? AND id = ?", opp.FirmID, opp.ContactID)
	return enc, ownName, similar, err
}

func (s *screenState) initFuzzyKeys(parties []partyKey) {
	s.prepareFuzzy(s.ownKey)
	for _, p := range parties {
		s.prepareFuzzy(p.NameKey)
	}
}

func (s *screenState) prepareFuzzy(key string) {
	if s.similar {
		if _, ok := s.fuzzy[key]; !ok {
			s.fuzzy[key] = NewFuzzyName(key)
		}
	}
}
