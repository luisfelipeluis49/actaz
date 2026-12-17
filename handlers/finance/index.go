package finance

import (
	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const restricted = "Processo restrito"

// Index serves GET /erp/financeiro.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewFinance()); err != nil {
		return web.Fail(err)
	}
	page, err := buildIndex(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func loadLedger(r *web.Request, firmID int64, page *pages.FinanceIndex) error {
	var err error
	if page.Accounts, err = svc.Accounts(r, firmID); err != nil {
		return err
	}
	if page.Categories, err = svc.Categories(r, firmID); err != nil {
		return err
	}
	if page.Entries, err = svc.Entries(r, firmID); err != nil {
		return err
	}

	return maskEntries(r, firmID, page.Entries)
}

func buildIndex(r *web.Request) (pages.FinanceIndex, error) {
	firm := *tenancy.CurrentFirm(r)
	page := pages.FinanceIndex{Firm: firm}
	if err := loadLedger(r, firm.ID, &page); err != nil {
		return page, err
	}
	rows, err := db.Select[pages.FinanceFiscal](r, "SELECT legal_form, tax_regime, revenue_recognition FROM firms WHERE id = ?", firm.ID)
	if err != nil || len(rows) == 0 {
		return page, orNotFound(err)
	}
	page.Fiscal = rows[0]
	page.PersonalExpenseWarning = rows[0].LegalForm == "autonomo_pf"
	page.ClientFundOverdueCount = ClientFundOverdue(r, firm.ID)

	return page, nil
}

// ClientFundOverdue counts the client-fund receipts whose deadline needs attention; the client-funds slice replaces it.
var ClientFundOverdue = func(_ *web.Request, _ int64) int { return 0 }

func orNotFound(err error) error {
	if err != nil {
		return err
	}

	return httperr.NotFound()
}

// maskEntries hides the case text of entries linked to a case the member may not see.
func maskEntries(r *web.Request, firmID int64, entries []svc.Entry) error {
	user := models.CurrentUser(r)
	for i := range entries {
		if entries[i].LegalCaseID == nil {
			continue
		}
		ref, err := caseReference(r, user.ID, firmID, *entries[i].LegalCaseID, "finance_entry")
		if err != nil {
			return err
		}
		if ref == nil {
			hide(&entries[i])
			continue
		}
		entries[i].CaseReference = ref
	}

	return nil
}

func hide(e *svc.Entry) {
	text := restricted
	e.CaseReference, e.Description = &text, text
	if e.ReversalReason != nil {
		e.ReversalReason = &text
	}
}

// caseReference is the case number (or title) of a case the member may open, nil when it is restricted.
func caseReference(r *web.Request, userID, firmID, caseID int64, source string) (*string, error) {
	visible, err := legalcase.CanViewID(r, userID, firmID, &caseID)
	if err != nil || !visible {
		return nil, err
	}
	found, err := legalcase.FindVisible(r, caseID)
	if err != nil {
		return nil, err
	}
	if auth.Authorize(r, policies.ViewCase(found)) != nil {
		return nil, nil
	}

	return openCaseReference(r, found, userID, source)
}

func openCaseReference(r *web.Request, found *models.LegalCase, userID int64, source string) (*string, error) {
	if err := legalcase.RecordView(r, found, userID, source); err != nil {
		return nil, err
	}
	text := legalcase.TextOf(found)
	ref := text.Title
	if text.CaseNumber != nil {
		ref = *text.CaseNumber
	}

	return &ref, nil
}
