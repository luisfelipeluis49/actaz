package obligations

import (
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/obligations"
	"github.com/luisfelipeluis49/actaz/support/exportguard"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// Index serves GET /erp/juridico/vencimentos.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewDocumentObligations()); err != nil {
		return web.Fail(err)
	}
	f, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}
	page, err := buildIndexPage(r, f)
	if err != nil {
		return web.Fail(err)
	}

	inertia.EncryptHistory(r)
	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildIndexPage(r *web.Request, f Filters) (pages.VencimentosIndex, error) {
	firm := *tenancy.CurrentFirm(r)
	user := models.CurrentUser(r)
	today := date.TodayIn(r, zone.Location)
	canManage := tenancy.Can(r, models.PermissionManageObligations)
	rows, total, err := filteredRows(r, user.ID, firm.ID, canManage, today, f)
	if err != nil {
		return pages.VencimentosIndex{}, err
	}
	members, cases, err := loadPageOptions(r, user.ID, firm.ID)
	if err != nil {
		return pages.VencimentosIndex{}, err
	}

	return pages.VencimentosIndex{
		Firm: firm, Rows: rows, Total: total, Truncated: total > maxRows,
		Filters: toPageFilters(f), Kinds: kindChoices(), Members: members,
		Cases: cases, CanManage: canManage, Today: today,
	}, nil
}

func loadPageOptions(r *web.Request, userID, firmID int64) ([]pages.ObligationMemberOption, []pages.ObligationCaseOption, error) {
	members, err := loadMembers(r, firmID)
	if err != nil {
		return nil, nil, err
	}
	cases, err := loadCaseOptions(r, userID, firmID)

	return members, cases, err
}

func filteredRows(r *web.Request, userID, firmID int64, canManage bool, today date.Date, f Filters) ([]pages.ObligationRow, int, error) {
	views, err := svc.ViewsFor(r, userID, firmID)
	if err != nil {
		return nil, 0, err
	}
	filtered := applyFilters(views, userID, f)
	rows, err := rowsWithContext(r, userID, firmID, canManage, today, filtered)
	if err != nil {
		return nil, 0, err
	}
	total := len(rows)
	if len(rows) > maxRows {
		rows = rows[:maxRows]
	}

	return rows, total, nil
}

func applyFilters(views []svc.ObligationView, userID int64, f Filters) []svc.ObligationView {
	openOnly := f.Status == nil || *f.Status != "todas"
	out := make([]svc.ObligationView, 0, len(views))
	for _, v := range views {
		if (!openOnly || v.IsOpen()) && matchesFilters(v, userID, f) {
			out = append(out, v)
		}
	}

	return out
}

func matchesFilters(v svc.ObligationView, userID int64, f Filters) bool {
	if f.Kind != nil && *f.Kind != "" && v.Kind != *f.Kind {
		return false
	}
	if f.Case != nil && *f.Case != "" {
		if v.LegalCaseID == nil || strconv.FormatInt(*v.LegalCaseID, 10) != *f.Case {
			return false
		}
	}

	return matchesResponsible(v.ResponsibleUserID, userID, f.Responsible)
}

func matchesResponsible(respID *int64, userID int64, filter *string) bool {
	if filter == nil || *filter == "" {
		return true
	}
	switch *filter {
	case "me":
		return respID != nil && *respID == userID
	case "none":
		return respID == nil
	default:
		want, err := strconv.ParseInt(*filter, 10, 64)
		return err == nil && respID != nil && *respID == want
	}
}

func toPageFilters(f Filters) pages.ObligationFilters {
	return pages.ObligationFilters{
		Kind: f.Kind, Responsible: f.Responsible, Case: f.Case,
		Status: f.Status, Obligation: f.Obligation,
	}
}

func kindChoices() []pages.ObligationChoice {
	out := make([]pages.ObligationChoice, 0, len(models.ObligationKinds))
	for _, k := range models.ObligationKinds {
		out = append(out, pages.ObligationChoice{Value: k, Label: svc.KindLabel(k)})
	}

	return out
}

// Export serves GET /erp/juridico/vencimentos/exportar.csv.
func Export(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewDocumentObligations()); err != nil {
		return web.Fail(err)
	}
	f, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}
	rows, err := loadExportRows(r, f)
	if err != nil {
		return web.Fail(err)
	}

	return csvResponse(rows)
}

func loadExportRows(r *web.Request, f Filters) ([]pages.ObligationRow, error) {
	user, firmID := models.CurrentUser(r), tenancy.FirmID(r)
	if err := exportguard.Authorize(r, firmID, user.ID); err != nil {
		return nil, err
	}
	views, err := svc.ViewsFor(r, user.ID, firmID)
	if err != nil {
		return nil, err
	}
	openOnly := f.Status == nil || *f.Status != "todas"
	filtered := filterOpenOnly(views, openOnly)
	today := date.TodayIn(r, zone.Location)
	rows, err := rowsWithContext(r, user.ID, firmID, tenancy.Can(r, models.PermissionManageObligations), today, filtered)
	if err != nil {
		return nil, err
	}

	return rows, exportguard.Record(r, firmID, user.ID, "vencimentos_csv", len(rows))
}

func filterOpenOnly(views []svc.ObligationView, openOnly bool) []svc.ObligationView {
	out := make([]svc.ObligationView, 0, len(views))
	for _, v := range views {
		if !openOnly || v.IsOpen() {
			out = append(out, v)
		}
	}

	return out
}

func csvResponse(rows []pages.ObligationRow) *web.Response {
	lines := make([]string, 0, len(rows)+1)
	lines = append(lines, "id,tipo,titulo,vencimento,status,responsavel,processo,observacoes")
	for _, row := range rows {
		lines = append(lines, csvLine(row))
	}

	return web.Text(strings.Join(lines, "\n")+"\n").
		WithHeader("Content-Type", "text/csv; charset=utf-8").
		WithHeader("Content-Disposition", `attachment; filename="vencimentos.csv"`).
		WithHeader("Cache-Control", "private, no-store").
		WithHeader("X-Content-Type-Options", "nosniff")
}

func csvLine(row pages.ObligationRow) string {
	cells := []string{
		strconv.FormatInt(row.ID, 10),
		row.KindLabel,
		row.Title,
		row.DueOn.Format("02/01/2006"),
		row.Status,
		deref(row.ResponsibleName),
		deref(row.CaseLabel),
		deref(row.Notes),
	}
	for i, c := range cells {
		cells[i] = exportguard.Cell(c)
	}

	return strings.Join(cells, ",")
}

func deref(s *string) string {
	if s == nil {
		return ""
	}

	return *s
}
