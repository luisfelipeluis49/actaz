package processmonitoring

import (
	"context"
	"slices"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/processmonitoringapi"
)

const (
	maxList      = 500
	visibleChunk = 1000
)

type monitorRow struct {
	ID                  int64   `db:"id"`
	LegalCaseID         int64   `db:"legal_case_id"`
	Tribunal            string  `db:"tribunal"`
	Provider            string  `db:"provider"`
	Active              bool    `db:"active"`
	LastCheckedAt       *string `db:"last_checked_at"`
	LastError           *string `db:"last_error"`
	ConsecutiveFailures int32   `db:"consecutive_failures"`
	Revision            int64   `db:"revision"`
	NewCount            int64   `db:"new_count"`
}

func (r monitorRow) toView() pages.MonitorView {
	var errLabel *string
	if r.LastError != nil {
		label := processmonitoringapi.ErrorLabel(*r.LastError)
		errLabel = &label
	}

	return pages.MonitorView{
		ID: r.ID, LegalCaseID: r.LegalCaseID, Tribunal: r.Tribunal, Provider: r.Provider,
		Active: r.Active, LastCheckedAt: r.LastCheckedAt, LastError: errLabel,
		ConsecutiveFailures: r.ConsecutiveFailures, Revision: r.Revision, NewCount: r.NewCount,
	}
}

// MonitorsVisibleTo returns monitors for cases userID may see, without dropping past 500 filler cases.
func MonitorsVisibleTo(ctx context.Context, userID, firmID int64) ([]pages.MonitorView, error) {
	monitored, err := db.Select[int64](ctx, "SELECT legal_case_id FROM process_monitors WHERE firm_id = ? ORDER BY active DESC, id DESC", firmID)
	if err != nil || len(monitored) == 0 {
		return []pages.MonitorView{}, err
	}
	ids, err := filterVisibleIDs(ctx, userID, firmID, monitored)
	if err != nil || len(ids) == 0 {
		return []pages.MonitorView{}, err
	}
	views, err := fetchMonitors(ctx, firmID, ids)
	if err != nil {
		return []pages.MonitorView{}, err
	}
	if len(views) > maxList {
		views = views[:maxList]
	}

	return views, nil
}

func filterVisibleIDs(ctx context.Context, userID, firmID int64, candidateIDs []int64) ([]int64, error) {
	viewer, err := legalcase.ViewerFor(ctx, userID, firmID)
	if err != nil || viewer.FirmID == 0 {
		return nil, err
	}
	visibleSQL, visibleArgs := viewer.VisibleCaseIDs(ctx)
	var out []int64
	for chunk := range slices.Chunk(candidateIDs, visibleChunk) {
		args := append(append([]any{}, visibleArgs...), chunk)
		rows, err := db.Select[int64](ctx, "SELECT id FROM legal_cases WHERE id IN ("+visibleSQL+") AND id = ANY(?)", args...)
		if err != nil {
			return nil, err
		}
		out = append(out, rows...)
	}

	return out, nil
}

const fetchMonitorsSQL = `SELECT monitor.id, monitor.legal_case_id, monitor.tribunal, monitor.provider, monitor.active,
		to_char(monitor.last_checked_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS last_checked_at,
		monitor.last_error, monitor.consecutive_failures, monitor.revision,
		(SELECT count(*) FROM process_movements AS m
			WHERE m.firm_id = monitor.firm_id AND m.monitor_id = monitor.id AND m.status = 'nova') AS new_count
	FROM process_monitors AS monitor
	WHERE monitor.firm_id = ? AND monitor.legal_case_id = ANY(?)
	ORDER BY monitor.active DESC, monitor.id DESC`

func fetchMonitors(ctx context.Context, firmID int64, caseIDs []int64) ([]pages.MonitorView, error) {
	rows, err := db.Select[monitorRow](ctx, fetchMonitorsSQL, firmID, caseIDs)
	if err != nil {
		return nil, err
	}
	out := make([]pages.MonitorView, 0, len(rows))
	for _, row := range rows {
		out = append(out, row.toView())
	}

	return out, nil
}

type movementRow struct {
	ID                   int64                   `db:"id"`
	OccurredAt           string                  `db:"occurred_at"`
	Code                 *string                 `db:"code"`
	DescriptionEncrypted crypt.Encrypted[string] `db:"description_encrypted"`
	Status               string                  `db:"status"`
	Revision             int64                   `db:"revision"`
}

const caseMovementsSQL = `SELECT id, to_char(occurred_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS occurred_at,
		code, description_encrypted, status, revision
	FROM process_movements
	WHERE firm_id = ? AND monitor_id = ?
	ORDER BY occurred_at DESC, id DESC
	LIMIT ?`

// CaseSection returns the monitor and latest movements for a visible case.
func CaseSection(ctx context.Context, firmID, legalCaseID int64, limit int) (*pages.MonitorView, []pages.MovementView, error) {
	monitors, err := fetchMonitors(ctx, firmID, []int64{legalCaseID})
	if err != nil || len(monitors) == 0 {
		return nil, []pages.MovementView{}, err
	}
	monitor := monitors[0]
	rows, err := db.Select[movementRow](ctx, caseMovementsSQL, firmID, monitor.ID, limit)
	if err != nil {
		return nil, []pages.MovementView{}, err
	}
	movements := make([]pages.MovementView, 0, len(rows))
	for _, row := range rows {
		movements = append(movements, pages.MovementView{
			ID: row.ID, OccurredAt: row.OccurredAt, Code: row.Code,
			Description: row.DescriptionEncrypted.Value, Status: row.Status, Revision: row.Revision,
		})
	}

	return &monitor, movements, nil
}

// CandidateCases lists visible judicial non-sealed cases with valid CNJ that are not actively monitored.
func CandidateCases(ctx context.Context, userID, firmID int64) ([]pages.CaseOption, error) {
	viewer, err := legalcase.ViewerFor(ctx, userID, firmID)
	if err != nil || viewer.FirmID == 0 {
		return []pages.CaseOption{}, err
	}
	visibleSQL, visibleArgs := viewer.VisibleCaseIDs(ctx)
	cases, err := model.Query[models.LegalCase]().
		WhereRaw("id IN ("+visibleSQL+")", visibleArgs...).
		WhereEq("case_type", models.CaseTypeJudicial).
		WhereEq("is_sealed", false).
		WhereRaw("id NOT IN (SELECT legal_case_id FROM process_monitors WHERE firm_id = ? AND active = TRUE)", firmID).
		OrderByDesc("id").Limit(maxList).Get(ctx)
	if err != nil {
		return []pages.CaseOption{}, err
	}

	return formatCandidates(cases), nil
}

func formatCandidates(cases []models.LegalCase) []pages.CaseOption {
	out := make([]pages.CaseOption, 0, len(cases))
	for i := range cases {
		text := legalcase.TextOf(&cases[i])
		if text.CaseNumber == nil {
			continue
		}
		num, err := cnj.Parse(*text.CaseNumber)
		if err != nil {
			continue
		}
		out = append(out, pages.CaseOption{ID: cases[i].ID, Label: num.String() + " — " + text.Title})
	}

	return out
}

// CaseTitles maps visible case IDs to their display labels.
func CaseTitles(ctx context.Context, userID, firmID int64, ids []int64) (map[int64]string, error) {
	out := make(map[int64]string)
	viewer, err := legalcase.ViewerFor(ctx, userID, firmID)
	if len(ids) == 0 || err != nil || viewer.FirmID == 0 {
		return out, err
	}
	visibleSQL, visibleArgs := viewer.VisibleCaseIDs(ctx)
	cases, err := model.Query[models.LegalCase]().
		WhereRaw("id IN ("+visibleSQL+")", visibleArgs...).WhereRaw("id = ANY(?)", ids).Get(ctx)
	for i := range cases {
		out[cases[i].ID] = formatCaseLabel(&cases[i])
	}

	return out, err
}

func formatCaseLabel(c *models.LegalCase) string {
	text := legalcase.TextOf(c)
	if text.CaseNumber != nil {
		return *text.CaseNumber + " — " + text.Title
	}

	return text.Title
}
