package crmconflicts

import (
	"context"
	"slices"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

type hitRecord struct {
	Fingerprints []string
	Kind         MatchKind
	Cleared      bool
}

type matchedCandidate struct {
	ID        int64
	Source    sourceKind
	Label     string
	WasSealed bool
	Name      string
	Hits      []hitRecord
}

type disclosureRow struct {
	ID      int64 `db:"id"`
	Sealed  bool  `db:"is_sealed"`
	Visible bool  `db:"visible"`
}

type sealState struct {
	sealed  bool
	visible bool
}

func discloseHits(ctx context.Context, opp models.Opportunity, viewer legalcase.Viewer, matched []matchedCandidate, visible map[int64]bool, redactSealed bool) (Screening, map[string]any, error) {
	current, err := loadSealStates(ctx, opp.FirmID, viewer, matched)
	if err != nil {
		return Screening{}, nil, err
	}
	state := &discloseAcc{visible: visible, current: current, redactSealed: redactSealed, disclosures: map[int64]bool{}}
	for _, candidate := range matched {
		state.apply(candidate)
	}
	state.finish()

	return state.result(), state.metadata(), nil
}

func loadSealStates(ctx context.Context, firmID int64, viewer legalcase.Viewer, matched []matchedCandidate) (map[int64]sealState, error) {
	ids := caseIDsFromMatched(matched)
	out := map[int64]sealState{}
	if len(ids) == 0 {
		return out, nil
	}
	visSQL, visArgs := viewer.VisibleCaseIDs(ctx)
	var rows []disclosureRow
	err := db.Table("legal_cases").WhereEq("firm_id", firmID).WhereIn("id", ids).
		Select("id", "is_sealed").SelectRaw("id IN ("+visSQL+") AS visible", visArgs...).
		SharedLock().SkipLocked().GetInto(ctx, &rows)
	if err != nil {
		return nil, err
	}
	for _, r := range rows {
		out[r.ID] = sealState{sealed: r.Sealed, visible: r.Visible}
	}

	return out, nil
}

func caseIDsFromMatched(matched []matchedCandidate) []int64 {
	seen, ids := map[int64]bool{}, []int64{}
	for _, m := range matched {
		if m.Source.isCase() && !seen[m.ID] {
			seen[m.ID] = true
			ids = append(ids, m.ID)
		}
	}

	return ids
}

type discloseAcc struct {
	visible          map[int64]bool
	current          map[int64]sealState
	redactSealed     bool
	hits             []VisibleHit
	fingerprints     []string
	disclosures      map[int64]bool
	hiddenUnresolved *bool
	sealedUnresolved *bool
	auditHits        int
	auditUnresolved  int
}

func (a *discloseAcc) apply(c matchedCandidate) {
	sealed, mayView := a.caseAccess(c)
	sealChanged := sealed != c.WasSealed
	sealed = sealed || c.WasSealed
	hidden := sealed && (a.redactSealed || !mayView || sealChanged)
	for _, hit := range c.Hits {
		a.recordHit(c, hit, sealed, mayView, hidden)
	}
}

func (a *discloseAcc) caseAccess(c matchedCandidate) (bool, bool) {
	if !c.Source.isCase() {
		return false, false
	}
	st, ok := a.current[c.ID]
	if !ok {
		return true, false
	}

	return st.sealed, st.visible && a.visible[c.ID]
}

func (a *discloseAcc) recordHit(c matchedCandidate, hit hitRecord, sealed, mayView, hidden bool) {
	if sealed {
		a.sealedUnresolved = orFlag(a.sealedUnresolved, !hit.Cleared)
	} else {
		a.auditHits++
		if !hit.Cleared {
			a.auditUnresolved++
		}
	}
	if hidden {
		a.hiddenUnresolved = orFlag(a.hiddenUnresolved, !hit.Cleared)

		return
	}
	a.addVisibleHit(c, hit, sealed, mayView)
}

func (a *discloseAcc) addVisibleHit(c matchedCandidate, hit hitRecord, sealed, mayView bool) {
	if sealed {
		a.disclosures[c.ID] = true
	}
	if !hit.Cleared {
		a.fingerprints = append(a.fingerprints, hit.Fingerprints[0])
	}
	kind := hit.Kind
	var caseID *int64
	if mayView {
		id := c.ID
		caseID = &id
	}
	a.hits = append(a.hits, VisibleHit{Kind: &kind, Source: c.Label, Name: c.Name, CaseID: caseID, Cleared: hit.Cleared})
}

func (a *discloseAcc) finish() {
	if a.hits == nil {
		a.hits = []VisibleHit{}
	}
	if a.hiddenUnresolved != nil {
		a.hits = append(a.hits, VisibleHit{
			Source: "sealed_case", Name: "Possível conflito com processo sigiloso", Cleared: !*a.hiddenUnresolved,
		})
	}
	if a.sealedUnresolved != nil {
		a.auditHits++
		if *a.sealedUnresolved {
			a.auditUnresolved++
		}
	}
	slices.Sort(a.fingerprints)
}

func (a *discloseAcc) result() Screening {
	unresolved := false
	for _, h := range a.hits {
		if !h.Cleared {
			unresolved = true
			break
		}
	}

	return Screening{
		Report: Report{
			Hits: a.hits, Unresolved: unresolved, SealedDisclosures: a.disclosures,
		},
		Fingerprints: a.fingerprints,
	}
}

func (a *discloseAcc) metadata() map[string]any {
	return map[string]any{"hits": a.auditHits, "unresolved": a.auditUnresolved}
}

func orFlag(prev *bool, val bool) *bool {
	next := (prev != nil && *prev) || val

	return &next
}
