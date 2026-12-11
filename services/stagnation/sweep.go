package stagnation

import (
	"cmp"
	"context"
	"slices"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/stallperiods"
)

// Report is what one sweep did, for logs and tests.
type Report struct {
	Opened, Refreshed, Resolved, Suppressed int
}

// Sweep is the daily job (#31, #106): for every firm it resolves open alerts
// whose case moved (or no longer qualifies), refreshes the others, and opens
// the alerts a case should have: one for the firm's threshold and one per
// statutory stall period. Idempotent: running it twice on the same day changes
// nothing. It never touches the case, its status or its deadlines.
func Sweep(ctx context.Context, now time.Time) (Report, error) {
	var report Report
	firms, err := model.Query[models.Firm]().OrderBy("id").Get(ctx)
	if err != nil {
		return report, err
	}
	for _, firm := range firms {
		if err := SweepFirm(ctx, firm.ID, now, &report); err != nil {
			return report, err
		}
	}

	return report, nil
}

// sweepState is what one firm's sweep reads once.
type sweepState struct {
	firmID    int64
	now       time.Time
	today     date.Date
	cases     map[int64]models.LegalCase
	movements map[int64]date.Date
	open      []models.StagnationAlert
	wants     map[key]wanted
}

// SweepFirm is Sweep for one firm.
func SweepFirm(ctx context.Context, firmID int64, now time.Time, report *Report) error {
	state, err := load(ctx, firmID, now.UTC())
	if err != nil {
		return err
	}
	stillOpen, err := state.reconcile(ctx, report)
	if err != nil {
		return err
	}

	return state.openMissing(ctx, stillOpen, report)
}

func load(ctx context.Context, firmID int64, now time.Time) (*sweepState, error) {
	state := &sweepState{firmID: firmID, now: now, today: SaoPauloDate(now), cases: map[int64]models.LegalCase{}}
	thresholds, err := ThresholdsFor(ctx, firmID)
	if err != nil {
		return nil, err
	}
	if err := state.read(ctx); err != nil {
		return nil, err
	}
	state.wants = state.wantedAlerts(thresholds)

	return state, nil
}

// read loads the firm's open alerts, swept cases and movements.
func (s *sweepState) read(ctx context.Context) error {
	var err error
	if s.open, err = model.Query[models.StagnationAlert]().WhereEq("firm_id", s.firmID).WhereEq("status", models.AlertOpen).Get(ctx); err != nil {
		return err
	}
	if s.movements, err = LastMovements(ctx, s.firmID, s.now); err != nil {
		return err
	}
	rows, err := model.Query[models.LegalCase]().WhereEq("firm_id", s.firmID).WhereIn("status", sweptStatuses).Get(ctx)
	for _, c := range rows {
		s.cases[c.ID] = c
	}

	return err
}

// wantedAlerts is what every case should have today, keyed by (case, kind).
func (s *sweepState) wantedAlerts(thresholds Thresholds) map[key]wanted {
	wants := map[key]wanted{}
	for id, c := range s.cases {
		var last *date.Date
		if on, ok := s.movements[id]; ok {
			last = &on
		}
		if w := assess(c, last, thresholds, s.today); w != nil {
			wants[key{id, models.KindThreshold}] = *w
		}
		for _, a := range stallperiods.Alerts(FactsOf(c), last, s.today) {
			wants[key{id, a.Kind}] = statutoryWanted(a)
		}
	}

	return wants
}

// reconcile refreshes the open alerts that still stand and resolves the rest.
func (s *sweepState) reconcile(ctx context.Context, report *Report) (map[key]bool, error) {
	stillOpen := map[key]bool{}
	for _, alert := range s.open {
		stands, err := s.settle(ctx, alert, report)
		if err != nil {
			return nil, err
		}
		if stands {
			stillOpen[key{alert.LegalCaseID, alert.Kind}] = true
		}
	}

	return stillOpen, nil
}

// settle refreshes an open alert that still stands, or resolves it.
func (s *sweepState) settle(ctx context.Context, alert models.StagnationAlert, report *Report) (bool, error) {
	want, ok := s.wants[key{alert.LegalCaseID, alert.Kind}]
	if ok && want.sameAlert(alert) {
		return true, s.refresh(ctx, alert, want, report)
	}
	report.Resolved++

	return false, resolve(ctx, alert, s.reason(alert, want, ok), s.now)
}

// reason is why an open alert that no longer stands was resolved.
func (s *sweepState) reason(alert models.StagnationAlert, want wanted, ok bool) string {
	counts := countsMovement(alert.Kind)
	switch {
	case ok && want.referenceOn.After(alert.LastMovementOn) && counts:
		return ResolvedByMovement
	case ok && want.referenceOn != alert.LastMovementOn:
		return ResolvedNotStagnant
	case ok:
		return ResolvedNextStage
	}
	if on, moved := s.movements[alert.LegalCaseID]; moved && on.After(alert.LastMovementOn) && counts {
		return ResolvedByMovement
	}

	return ResolvedNotStagnant
}

func (s *sweepState) refresh(ctx context.Context, alert models.StagnationAlert, want wanted, report *Report) error {
	responsible := s.cases[alert.LegalCaseID].ResponsibleUserID
	days, threshold := int32(want.days), int32(want.threshold) //nolint:gosec // day counts are far below int32.
	if alert.DaysWithoutMovement == days && alert.ThresholdDays == threshold && sameID(alert.ResponsibleUserID, responsible) &&
		sameDate(alert.LegalDate, want.legalDate) {
		return nil
	}
	report.Refreshed++

	return model.Update(ctx, &alert, map[string]any{
		"days_without_movement": days, "threshold_days": threshold, "responsible_user_id": responsible, "legal_date": want.legalDate,
	})
}

// openMissing opens the alerts a case should have and none is open for,
// unless a dismissal still silences that stage.
func (s *sweepState) openMissing(ctx context.Context, stillOpen map[key]bool, report *Report) error {
	dismissed, err := s.latestDismissed(ctx)
	if err != nil {
		return err
	}
	for _, k := range s.sortedKeys() {
		if stillOpen[k] {
			continue
		}
		if err := s.openOne(ctx, k, dismissed, report); err != nil {
			return err
		}
	}

	return nil
}

func (s *sweepState) openOne(ctx context.Context, k key, dismissed map[key]models.StagnationAlert, report *Report) error {
	want := s.wants[k]
	if prior, ok := dismissed[k]; ok && prior.SuppressesStage(want.stage, want.referenceOn, s.today) {
		report.Suppressed++

		return nil
	}
	report.Opened++

	return open(ctx, s.cases[k.caseID], k.kind, want)
}

// sortedKeys orders the wanted alerts so a sweep always opens them in the same order.
func (s *sweepState) sortedKeys() []key {
	keys := make([]key, 0, len(s.wants))
	for k := range s.wants {
		keys = append(keys, k)
	}
	slices.SortFunc(keys, func(a, b key) int { return cmp.Or(cmp.Compare(a.caseID, b.caseID), cmp.Compare(a.kind, b.kind)) })

	return keys
}

// latestDismissed is the newest dismissed alert of every (case, kind).
func (s *sweepState) latestDismissed(ctx context.Context) (map[key]models.StagnationAlert, error) {
	rows, err := model.Query[models.StagnationAlert]().WhereEq("firm_id", s.firmID).WhereEq("status", models.AlertDismissed).OrderBy("id").Get(ctx)
	if err != nil {
		return nil, err
	}
	latest := map[key]models.StagnationAlert{}
	for _, a := range rows {
		latest[key{a.LegalCaseID, a.Kind}] = a
	}

	return latest, nil
}
