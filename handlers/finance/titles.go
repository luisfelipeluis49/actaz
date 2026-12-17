package finance

import (
	"fmt"
	"math/big"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/exportguard"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const collectionNote = "Protesto de faturas, duplicatas e inscrição em cadastros de inadimplentes são vedados (CED arts. 52–54). " +
	"Antes de cobrança judicial, é necessário renunciar ao mandato."

// TitleIndex handles GET /erp/financeiro/titulos.
func TitleIndex(r *web.Request) *web.Response {
	page, err := buildTitles(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildTitles(r *web.Request) (pages.FinanceTitles, error) {
	if err := auth.Authorize(r, policies.ViewFinance()); err != nil {
		return pages.FinanceTitles{}, err
	}
	firm := *tenancy.CurrentFirm(r)
	kind, q, err := titleFilters(r, firm.ID)
	if err != nil {
		return pages.FinanceTitles{}, err
	}
	titles, err := filteredTitles(r, firm.ID, kind, q)
	if err != nil {
		return pages.FinanceTitles{}, err
	}
	page := pages.FinanceTitles{Firm: firm, Kind: kind, Filters: q.TitleFilters, Titles: titles, CollectionNote: collectionNote,
		Reminders: []any{}, ChargePreviews: []any{}}

	return page, fillTitlePage(r, firm.ID, &page)
}

func filteredTitles(r *web.Request, firmID int64, kind string, q titleQuery) ([]svc.FinanceTitle, error) {
	titles, err := maskedTitles(r, firmID, kind)

	return applyTitleFilters(titles, q), err
}

func fillTitlePage(r *web.Request, firmID int64, page *pages.FinanceTitles) error {
	var err error
	if page.Accounts, err = svc.Accounts(r, firmID); err != nil {
		return err
	}
	if page.Categories, err = svc.Categories(r, firmID); err != nil {
		return err
	}
	if page.Settlements, err = svc.TitleSettlements(r, firmID, page.Kind); err != nil {
		return err
	}
	page.PreviewDate = svc.Today(r)
	page.Totals = titleTotals(page.Titles, page.Settlements, page.PreviewDate)

	return nil
}

// titleTotals sums open, overdue and this month's received cents with arbitrary precision.
func titleTotals(titles []svc.FinanceTitle, settlements []svc.TitleSettlement, today string) pages.FinanceTitleTotals {
	open, overdue, paid := new(big.Int), new(big.Int), new(big.Int)
	listed := map[int64]bool{}
	for _, t := range titles {
		listed[t.ID] = true
		addCents(open, t.OutstandingCents, t.Status == "aberto" || t.Status == "parcial")
		addCents(overdue, t.OutstandingCents, t.Overdue)
	}
	for _, s := range settlements {
		addCents(paid, s.EntryAmountCents, !s.Reversed && strings.HasPrefix(s.PaidOn, today[:7]) && listed[s.TitleID])
	}

	return pages.FinanceTitleTotals{OpenCents: open.String(), OverdueCents: overdue.String(), PaidPeriodCents: paid.String()}
}

func addCents(sum *big.Int, value string, include bool) {
	if !include {
		return
	}
	if n, ok := new(big.Int).SetString(value, 10); ok {
		sum.Add(sum, n)
	}
}

// maskedTitles hides the case text of titles linked to a case the member may not see.
func maskedTitles(r *web.Request, firmID int64, kind string) ([]svc.FinanceTitle, error) {
	titles, err := svc.Titles(r, firmID, kind)
	if err != nil {
		return nil, err
	}
	for i := range titles {
		if err := maskTitle(r, firmID, &titles[i]); err != nil {
			return nil, err
		}
	}

	return titles, nil
}

func maskTitle(r *web.Request, firmID int64, t *svc.FinanceTitle) error {
	if t.LegalCaseID == nil {
		return nil
	}
	ref, err := caseReference(r, models.CurrentUser(r).ID, firmID, *t.LegalCaseID, "finance_title")
	if ref == nil {
		restrictTitle(t)
	} else {
		t.CaseReference = ref
	}

	return err
}

func restrictTitle(t *svc.FinanceTitle) {
	text := restricted
	t.CaseReference, t.Description, t.ContactName = &text, text, &text
	t.ContactID, t.DocumentNumber = nil, nil
}

// ensureTitleCaseVisible answers 404 when the title is tied to a case the member cannot see.
func ensureTitleCaseVisible(r *web.Request, firmID, titleID int64) error {
	ids, err := db.Select[*int64](r, "SELECT legal_case_id FROM finance_title_links WHERE firm_id = ? AND title_id = ?", firmID, titleID)
	if err != nil || len(ids) == 0 || ids[0] == nil {
		return err
	}
	if err := ensureExists(r, firmID, "legal_cases", *ids[0]); err != nil {
		return err
	}
	visible, err := legalcase.CanViewID(r, models.CurrentUser(r).ID, firmID, ids[0])
	if err == nil && !visible {
		return httperr.NotFound()
	}

	return err
}

const titleCSVHeader = "id,tipo,categoria,descricao,documento,vencimento,competencia,valor_centavos,pago_centavos,saldo_centavos,status,contato,processo"

// ExportTitles handles GET /erp/financeiro/titulos.csv.
func ExportTitles(r *web.Request) *web.Response {
	titles, err := exportableTitles(r)
	if err != nil {
		return web.Fail(err)
	}
	lines := []string{titleCSVHeader}
	for _, t := range titles {
		lines = append(lines, titleCSVLine(t))
	}

	return csvResponse("contas-financeiras.csv", strings.Join(lines, "\r\n")+"\r\n")
}

func exportableTitles(r *web.Request) ([]svc.FinanceTitle, error) {
	if err := auth.Authorize(r, policies.ViewFinance()); err != nil {
		return nil, err
	}
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	if err := exportguard.Authorize(r, firmID, userID); err != nil {
		return nil, err
	}
	kind, q, err := titleFilters(r, firmID)
	if err != nil {
		return nil, err
	}
	titles, err := maskedTitles(r, firmID, kind)
	if err != nil {
		return nil, err
	}
	titles = applyTitleFilters(titles, q)

	return titles, exportguard.Record(r, firmID, userID, "finance_titles_csv", len(titles))
}

func titleCSVLine(t svc.FinanceTitle) string {
	cell := exportguard.Cell
	return fmt.Sprintf("%d,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s", t.ID, cell(t.Kind), cell(t.CategoryName), cell(t.Description),
		cell(deref(t.DocumentNumber)), t.DueOn, t.CompetenceMonth, t.AmountCents, t.PaidCents, t.OutstandingCents, cell(t.Status),
		cell(deref(t.ContactName)), cell(deref(t.CaseReference)))
}

func deref(s *string) string {
	if s == nil {
		return ""
	}

	return *s
}
