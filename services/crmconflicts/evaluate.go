package crmconflicts

import (
	"context"
	"encoding/json"
	"fmt"
	"strings"
	"time"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

func (s *screenState) scanSources(ctx context.Context) (bool, error) {
	for _, src := range allSources {
		if len(s.parties) == 0 && !src.isOpponent() {
			continue
		}
		if ok, err := s.scanSource(ctx, src); err != nil || !ok {
			return ok, err
		}
	}
	return true, nil
}

func (s *screenState) scanSource(ctx context.Context, src sourceKind) (bool, error) {
	var cursor int64
	for {
		page, limit, ok, err := s.nextCandidatePage(ctx, src, cursor)
		if err != nil || !ok {
			return ok, err
		}
		ok, nextCursor, err := s.scanPage(ctx, src, page)
		if err != nil || !ok || int64(len(page)) < limit {
			return ok, err
		}
		cursor = nextCursor
	}
}

func (s *screenState) nextCandidatePage(ctx context.Context, src sourceKind, cursor int64) ([]candidateRow, int64, bool, error) {
	if time.Now().After(s.budget.deadline) {
		return nil, 0, false, nil
	}
	if err := setDeadline(ctx, s.budget.deadline); err != nil {
		return nil, 0, false, err
	}
	limit := min(pageSize, s.budget.candidates+1)
	page, err := candidatePage(ctx, src, s.opp.FirmID, s.opp.ContactID, cursor, limit)
	if err != nil {
		return nil, 0, false, err
	}
	s.budget.candidates -= int64(len(page))
	if s.budget.candidates < 0 {
		return nil, 0, false, nil
	}
	return page, limit, true, nil
}

func (s *screenState) scanPage(ctx context.Context, src sourceKind, page []candidateRow) (bool, int64, error) {
	docs, ok, err := contactDocuments(ctx, s.opp.FirmID, pageContactIDs(page), &s.budget)
	if err != nil || !ok {
		return ok, 0, err
	}
	var cursor int64
	for _, row := range page {
		cursor = row.ID
		if ok := s.evalCandidate(src, row, docIndexes(s.keys, s.opp.FirmID, docs[deref(row.ContactID)])); !ok {
			return false, 0, nil
		}
	}
	return true, cursor, nil
}

func pageContactIDs(page []candidateRow) []int64 {
	var ids []int64
	for _, r := range page {
		if r.ContactID != nil {
			ids = append(ids, *r.ContactID)
		}
	}
	return ids
}

func (s *screenState) evalCandidate(src sourceKind, row candidateRow, indexes map[string]string) bool {
	name := candidateName(s.enc, src, row)
	key := NormalizeName(name)
	if row.NameKey != nil {
		key = *row.NameKey
	}
	s.prepareFuzzy(key)
	hits, ok := s.compareCandidate(src, row, key, indexes)
	if !ok {
		return false
	}
	if len(hits) > 0 {
		s.recordMatch(src, row, name, hits)
	}
	return true
}

func (s *screenState) recordMatch(src sourceKind, row candidateRow, name string, hits []hitRecord) {
	if src.isRecord() {
		name = ""
	}
	s.matched = append(s.matched, matchedCandidate{
		ID: row.ID, Source: src, Label: src.label(row.IsClient), WasSealed: row.Sealed, Name: name, Hits: hits,
	})
}

func (s *screenState) compareCandidate(src sourceKind, row candidateRow, key string, indexes map[string]string) ([]hitRecord, bool) {
	var hits []hitRecord
	for _, cmp := range s.comparisons(src, row, indexes) {
		if s.budget.comparisons == 0 || time.Now().After(s.budget.deadline) {
			return nil, false
		}
		s.budget.comparisons--
		if hit, matched, ok := s.matchOne(src, row, key, cmp); !ok {
			return nil, false
		} else if matched {
			hits = append(hits, hit)
		}
	}
	return hits, true
}

type comparison struct {
	partyID   int64
	subject   string
	document  *string
	otherDocs map[string]string
}

func (s *screenState) comparisons(src sourceKind, row candidateRow, indexes map[string]string) []comparison {
	if src.isOpponent() {
		return []comparison{{0, s.ownKey, row.DocumentIndex, s.ownIdx}}
	}
	out := make([]comparison, 0, len(s.parties))
	for _, p := range s.parties {
		out = append(out, comparison{p.ID, p.NameKey, p.DocumentIndex, indexes})
	}
	return out
}

func (s *screenState) matchOne(src sourceKind, row candidateRow, key string, cmp comparison) (hitRecord, bool, bool) {
	matchDoc, matchedIdx := matchedDocIndex(src, row, cmp)
	kind, ok := s.matchKind(cmp.subject, cmp.document, key, matchedIdx)
	if !ok {
		return hitRecord{}, false, true
	}
	if s.budget.matches == 0 {
		return hitRecord{}, false, false
	}
	s.budget.matches--
	docVal := matchDoc
	if src.isRecord() {
		docVal = matchedIdx
	}
	return hitRecord{Fingerprints: s.hitFingerprints(src, row, cmp, kind, key, docVal), Kind: kind}, true, true
}

func matchedDocIndex(src sourceKind, row candidateRow, cmp comparison) (*string, *string) {
	var matchDoc *string
	if cmp.document != nil {
		if digits, ok := cmp.otherDocs[*cmp.document]; ok {
			matchDoc = &digits
		}
	}
	if src == srcFormerLead || src == srcFormerClient {
		return matchDoc, row.DocumentIndex
	}
	if matchDoc != nil {
		return matchDoc, cmp.document
	}
	return matchDoc, nil
}

func (s *screenState) matchKind(subject string, doc *string, key string, matchedIdx *string) (MatchKind, bool) {
	if kind, ok := ExactMatch(subject, doc, key, matchedIdx); ok {
		return kind, true
	}
	left, right := s.fuzzy[subject], s.fuzzy[key]
	if left != nil && right != nil && left.IsSimilar(right) {
		return SimilarName, true
	}
	return "", false
}

func (s *screenState) hitFingerprints(src sourceKind, row candidateRow, cmp comparison, kind MatchKind, key string, docVal *string) []string {
	payload, _ := json.Marshal([]any{s.opp.ID, cmp.partyID, src.label(row.IsClient), row.ID, kind, cmp.subject, key, docVal})
	fps := make([]string, 0, len(s.keys))
	for _, k := range s.keys {
		fps = append(fps, sealed.Index(k, sealed.LabelConflictHit, s.opp.FirmID, string(payload)))
	}
	return fps
}

func (s *screenState) finalize(ctx context.Context) (Screening, map[string]any, bool, error) {
	if err := setDeadline(ctx, s.budget.deadline); err != nil {
		return Screening{}, nil, false, err
	}
	if err := s.markCleared(ctx); err != nil {
		return Screening{}, nil, false, err
	}
	if err := setDeadline(ctx, s.budget.deadline); err != nil {
		return Screening{}, nil, false, err
	}
	scr, meta, err := discloseHits(ctx, s.opp, s.viewer, s.matched, s.visible, s.redact)
	if err != nil {
		return Screening{}, nil, false, err
	}
	scr.Report.SimilarNamesAvailable = s.similar
	scr.Report.CanClear = policies.CanClearConflicts(ctx, &s.opp) && len(scr.Fingerprints) > 0
	scr.Report.Snapshot = sealed.Index(s.keys[0], sealed.LabelConflictSnapshot, s.opp.FirmID, fmt.Sprintf("%d:%s", s.opp.ID, strings.Join(scr.Fingerprints, ",")))
	return scr, meta, true, nil
}

func (s *screenState) markCleared(ctx context.Context) error {
	allFps := collectFingerprints(s.matched)
	if len(allFps) == 0 {
		return nil
	}
	raw, _ := json.Marshal(allFps)
	rows, err := db.Select[string](ctx, `SELECT DISTINCT f.fingerprint FROM conflict_clearances
		CROSS JOIN LATERAL jsonb_array_elements_text(fingerprints) AS f(fingerprint)
		WHERE firm_id = ? AND opportunity_id = ? AND fingerprint IN (SELECT jsonb_array_elements_text(?::jsonb))`,
		s.opp.FirmID, s.opp.ID, string(raw))
	if err != nil {
		return err
	}
	applyCleared(s.matched, toSet(rows))
	return nil
}

func toSet(rows []string) map[string]bool {
	cleared := make(map[string]bool, len(rows))
	for _, r := range rows {
		cleared[r] = true
	}
	return cleared
}

func collectFingerprints(matched []matchedCandidate) []string {
	var out []string
	for _, c := range matched {
		for _, h := range c.Hits {
			out = append(out, h.Fingerprints...)
		}
	}
	return out
}

func applyCleared(matched []matchedCandidate, cleared map[string]bool) {
	for i := range matched {
		for j := range matched[i].Hits {
			for _, fp := range matched[i].Hits[j].Fingerprints {
				if cleared[fp] {
					matched[i].Hits[j].Cleared = true
					break
				}
			}
		}
	}
}

type docRow struct {
	ContactID int64  `db:"contact_id"`
	CNPJ      string `db:"cnpj"`
}

func contactDocuments(ctx context.Context, firmID int64, ids []int64, b *budget) (map[int64][]string, bool, error) {
	out := map[int64][]string{}
	if len(ids) == 0 {
		return out, true, nil
	}
	if err := setDeadline(ctx, b.deadline); err != nil {
		return nil, false, err
	}
	var rows []docRow
	err := db.Table("domicilio_clients").WhereEq("firm_id", firmID).WhereIn("contact_id", ids).
		Select("contact_id", "cnpj").Limit(b.documents+1).GetInto(ctx, &rows)
	if err != nil || len(rows) > b.documents {
		return nil, false, err
	}
	b.documents -= len(rows)
	for _, r := range rows {
		out[r.ContactID] = append(out[r.ContactID], r.CNPJ)
	}
	return out, true, nil
}

func docIndexes(keys [][]byte, firmID int64, docs []string) map[string]string {
	out := map[string]string{}
	for _, digits := range docs {
		for _, k := range keys {
			out[sealed.Index(k, sealed.LabelConflictDocument, firmID, digits)] = digits
		}
	}
	return out
}

func deref(p *int64) int64 {
	if p == nil {
		return 0
	}
	return *p
}
