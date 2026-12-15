package portal

import (
	"database/sql"
	"errors"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/portal"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// Index handles GET /portal.
func Index(r *web.Request) *web.Response {
	client := currentClient(r)
	cases, err := model.Query[models.LegalCase]().
		WhereEq("firm_id", client.Firm.ID).WhereEq("contact_id", client.Contact.ID).
		WhereEq("portal_enabled", true).WhereEq("is_sealed", false).
		OrderByDesc("updated_at").OrderByDesc("id").Get(r)
	if err != nil {
		return web.Fail(err)
	}
	views, err := buildCaseSummaries(r, client, cases)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)
	return pages.Render(r, pages.PortalIndex{
		Firm: pages.PortalFirmViewFrom(client.Firm), ContactName: client.Contact.Name, Cases: views,
	})
}

// ShowCase handles GET /portal/processos/{id}.
func ShowCase(r *web.Request) *web.Response {
	client := currentClient(r)
	caseID, err := r.PathInt("id")
	if err != nil {
		return web.Fail(err)
	}
	lc, err := findPortalCase(r, client, caseID)
	if err != nil {
		return web.Fail(err)
	}
	page, err := buildCaseShowPage(r, client, lc)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)
	return pages.Render(r, page)
}

func findPortalCase(r *web.Request, client *portal.AuthenticatedClient, caseID int64) (models.LegalCase, error) {
	lc, err := model.Query[models.LegalCase]().
		WhereEq("firm_id", client.Firm.ID).WhereEq("id", caseID).
		WhereEq("contact_id", client.Contact.ID).WhereEq("portal_enabled", true).
		WhereEq("is_sealed", false).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return models.LegalCase{}, httperr.NotFound()
	}
	return lc, err
}

func buildCaseShowPage(r *web.Request, client *portal.AuthenticatedClient, lc models.LegalCase) (pages.PortalCaseShow, error) {
	movements, err := loadPortalMovements(r, client.Firm.ID, lc.ID)
	if err != nil {
		return pages.PortalCaseShow{}, err
	}
	deadlines, err := loadPortalDeadlines(r, client.Firm.ID, lc.ID)
	if err != nil {
		return pages.PortalCaseShow{}, err
	}
	reqs, openCount, err := loadPortalRequests(r, client, lc.ID)
	if err != nil {
		return pages.PortalCaseShow{}, err
	}
	return finishCaseShowPage(r, client, lc, movements, deadlines, reqs, openCount)
}

func finishCaseShowPage(r *web.Request, client *portal.AuthenticatedClient, lc models.LegalCase, m []pages.PortalMovementView, d []pages.PortalDeadlineView, reqs []pages.PortalDocumentRequestView, open int64) (pages.PortalCaseShow, error) {
	ip, ua := reqMeta(r)
	if err := portal.RecordAudit(r, client.Firm.ID, &client.Contact.ID, &lc.ID, nil, "portal.case.viewed", ip, ua, nil); err != nil {
		return pages.PortalCaseShow{}, err
	}
	return pages.PortalCaseShow{
		Firm: pages.PortalFirmViewFrom(client.Firm), ContactName: client.Contact.Name,
		LegalCase: toCaseSummary(lc, encryptedStr(lc.PortalStatusSummary), open), Movements: m, Deadlines: d, DocumentRequests: reqs,
	}, nil
}

func buildCaseSummaries(r *web.Request, client *portal.AuthenticatedClient, cases []models.LegalCase) ([]pages.PortalCaseSummary, error) {
	counts, err := openRequestCounts(r, client)
	if err != nil {
		return nil, err
	}
	out := make([]pages.PortalCaseSummary, 0, len(cases))
	for _, c := range cases {
		out = append(out, toCaseSummary(c, encryptedStr(c.PortalStatusSummary), counts[c.ID]))
	}
	return out, nil
}

func encryptedStr(v *crypt.Encrypted[string]) *string {
	if v == nil {
		return nil
	}
	s := v.Value
	return &s
}

func openRequestCounts(r *web.Request, client *portal.AuthenticatedClient) (map[int64]int64, error) {
	type cntRow struct {
		LegalCaseID int64 `db:"legal_case_id"`
		Cnt         int64 `db:"cnt"`
	}
	rows, err := db.Select[cntRow](r, `SELECT legal_case_id, count(*) AS cnt FROM document_requirements
WHERE firm_id = ? AND contact_id = ? AND portal_requested = true AND status IN ('pendente', 'requer_atencao', 'recusado')
GROUP BY legal_case_id`, client.Firm.ID, client.Contact.ID)
	if err != nil {
		return nil, err
	}
	m := make(map[int64]int64, len(rows))
	for _, row := range rows {
		m[row.LegalCaseID] = row.Cnt
	}
	return m, nil
}

type portalPubRow struct {
	ID               int64     `db:"id"`
	AvailabilityDate date.Date `db:"availability_date"`
	SummaryEnc       string    `db:"portal_summary_encrypted"`
}

func loadPortalMovements(r *web.Request, firmID, caseID int64) ([]pages.PortalMovementView, error) {
	rows, err := db.Select[portalPubRow](r, `SELECT id, availability_date, portal_summary_encrypted
FROM publications WHERE firm_id = ? AND legal_case_id = ? AND portal_visible = true
  AND portal_summary_approved_at IS NOT NULL AND portal_summary_encrypted IS NOT NULL
ORDER BY availability_date DESC, id DESC LIMIT 50`, firmID, caseID)
	if err != nil {
		return nil, err
	}
	return decodePortalMovements(r, rows)
}

func decodePortalMovements(r *web.Request, rows []portalPubRow) ([]pages.PortalMovementView, error) {
	out := make([]pages.PortalMovementView, 0, len(rows))
	for _, row := range rows {
		sum, err := crypt.DecryptString(r, row.SummaryEnc)
		if err != nil {
			return nil, err
		}
		out = append(out, pages.PortalMovementView{ID: row.ID, AvailabilityDate: row.AvailabilityDate, Summary: sum})
	}
	return out, nil
}

type portalDlRow struct {
	ID            int64      `db:"id"`
	Title         string     `db:"title"`
	Kind          string     `db:"kind"`
	SoftDeadline  date.Date  `db:"soft_deadline"`
	FatalDeadline date.Date  `db:"fatal_deadline"`
	CompletedAt   *date.Date `db:"completed_at"`
}

func loadPortalDeadlines(r *web.Request, firmID, caseID int64) ([]pages.PortalDeadlineView, error) {
	rows, err := db.Select[portalDlRow](r, `SELECT id, title, kind, soft_deadline, fatal_deadline, completed_at
FROM deadlines WHERE firm_id = ? AND legal_case_id = ? AND portal_visible = true AND cancelled_at IS NULL
ORDER BY fatal_deadline ASC, id ASC LIMIT 50`, firmID, caseID)
	if err != nil {
		return nil, err
	}
	out := make([]pages.PortalDeadlineView, 0, len(rows))
	for _, d := range rows {
		out = append(out, pages.PortalDeadlineView{
			ID: d.ID, Title: d.Title, Kind: d.Kind, KindLabel: deadlineKindLabel(d.Kind),
			SoftDeadline: d.SoftDeadline, FatalDeadline: d.FatalDeadline, StatusLabel: deadlineStatusLabel(d.CompletedAt != nil),
		})
	}
	return out, nil
}

func loadPortalRequests(r *web.Request, client *portal.AuthenticatedClient, caseID int64) ([]pages.PortalDocumentRequestView, int64, error) {
	rows, err := model.Query[models.DocumentRequirement]().
		WhereEq("firm_id", client.Firm.ID).WhereEq("legal_case_id", caseID).
		WhereEq("contact_id", client.Contact.ID).WhereEq("portal_requested", true).
		OrderByDesc("id").Get(r)
	if err != nil {
		return nil, 0, err
	}
	return decodePortalRequests(r, rows)
}

func decodePortalRequests(r *web.Request, rows []models.DocumentRequirement) ([]pages.PortalDocumentRequestView, int64, error) {
	out := make([]pages.PortalDocumentRequestView, 0, len(rows))
	var open int64
	for _, req := range rows {
		v, err := toReqView(r, req)
		if err != nil {
			return nil, 0, err
		}
		if v.CanUpload {
			open++
		}
		out = append(out, v)
	}
	return out, open, nil
}
