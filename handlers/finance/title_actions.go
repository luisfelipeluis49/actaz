package finance

import (
	"strings"
	"unicode/utf8"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/sod"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

func titlesPath(kind string) string { return "/erp/financeiro/titulos?kind=" + kind }

// titleKind returns the kind of a title of the firm.
func titleKind(r *web.Request, firmID, titleID int64) (string, error) {
	return db.SelectOne[string](r, "SELECT kind FROM finance_titles WHERE firm_id = ? AND id = ?", firmID, titleID)
}

// enforceTitleSod stops whoever created a title from settling or cancelling it.
func enforceTitleSod(r *web.Request, firmID, titleID int64) error {
	creators, err := db.Select[int64](r, `SELECT fu.user_id FROM finance_titles t
		JOIN firm_user fu ON fu.firm_id = t.firm_id AND fu.id = t.created_by WHERE t.firm_id = ? AND t.id = ?`, firmID, titleID)
	if err != nil || len(creators) == 0 {
		return err
	}

	return sod.Enforce(r, firmID, models.CurrentUser(r).ID, &creators[0], sod.FinanceTitleSettle, "FinanceTitle", titleID)
}

// SettleInput validates POST /erp/financeiro/titulos/{id}/baixas.
type SettleInput struct {
	AccountID    *int64 `json:"account_id"`
	PrincipalBRL string `json:"principal_brl"`
	AcrescimoBRL string `json:"acrescimo_brl"`
	DescontoBRL  string `json:"desconto_brl"`
	PaidOn       string `json:"paid_on"`
}

type accountTarget struct {
	AccountID any `json:"account_id"`
}

// SettleTitle handles POST /erp/financeiro/titulos/{id}/baixas.
func SettleTitle(r *web.Request) *web.Response {
	kind, err := settleTitle(r)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(titlesPath(kind))
}

// manageTitle authorizes, resolves {id} inside the firm, checks the case is visible and returns the title kind.
func manageTitle(r *web.Request) (id int64, kind string, err error) {
	if err := auth.Authorize(r, policies.ManageFinance()); err != nil {
		return 0, "", err
	}
	firmID := tenancy.FirmID(r)
	if id, err = pathID(r, firmID, "finance_titles"); err != nil {
		return 0, "", err
	}
	if err = ensureTitleCaseVisible(r, firmID, id); err != nil {
		return 0, "", err
	}
	kind, err = titleKind(r, firmID, id)

	return id, kind, err
}

func settleTitle(r *web.Request) (string, error) {
	id, kind, err := manageTitle(r)
	if err != nil {
		return "", err
	}
	firmID := tenancy.FirmID(r)
	input, err := settlementInput(r, firmID, id)
	if err != nil {
		return "", err
	}
	_, err = svc.SettleTitle(r, firmID, id, input)

	return kind, err
}

// settlementInput checks the account first (404), then SoD, then the amounts (422).
func settlementInput(r *web.Request, firmID, titleID int64) (svc.NewSettlement, error) {
	raw, err := r.Bind[accountTarget]()
	if err != nil {
		return svc.NewSettlement{}, err
	}
	if id, ok := optionalTarget(raw.AccountID); ok {
		if err := ensureExists(r, firmID, "finance_accounts", id); err != nil {
			return svc.NewSettlement{}, err
		}
	}
	in, err := r.Validate[SettleInput]()
	if err != nil {
		return svc.NewSettlement{}, err
	}
	if err := enforceTitleSod(r, firmID, titleID); err != nil {
		return svc.NewSettlement{}, err
	}

	return newSettlement(r, in)
}

func newSettlement(r *web.Request, in SettleInput) (svc.NewSettlement, error) {
	principal, ok1 := svc.ParseBRLCents(in.PrincipalBRL)
	extra, ok2 := svc.ParseBRLCents(in.AcrescimoBRL)
	discount, ok3 := svc.ParseBRLCents(in.DescontoBRL)
	if !ok1 || !ok2 || !ok3 || principal <= 0 || !validDate(in.PaidOn) {
		return svc.NewSettlement{}, httperr.Field("principal_brl", "Informe valores válidos para a baixa.")
	}
	account, err := requireID("account_id", in.AccountID)

	return svc.NewSettlement{AccountID: account, PrincipalCents: principal, AcrescimoCents: extra, DescontoCents: discount, PaidOn: in.PaidOn,
		CreatedBy: tenancy.From(r).Membership.ID, AuditUserID: models.CurrentUser(r).ID}, err
}

// UndoSettlement handles POST /erp/financeiro/baixas/{id}/estornos.
func UndoSettlement(r *web.Request) *web.Response {
	kind, err := undoSettlement(r)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(titlesPath(kind))
}

func undoSettlement(r *web.Request) (string, error) {
	if err := auth.Authorize(r, policies.ManageFinance()); err != nil {
		return "", err
	}
	firmID := tenancy.FirmID(r)
	id, err := pathID(r, firmID, "finance_title_settle")
	if err != nil {
		return "", err
	}
	row, err := settlementOwner(r, firmID, id)
	if err != nil {
		return "", err
	}

	return row.Kind, undoOn(r, firmID, id)
}

func undoOn(r *web.Request, firmID, id int64) error {
	_, err := svc.UndoTitleSettlement(r, firmID, id, tenancy.From(r).Membership.ID, models.CurrentUser(r).ID, svc.Today(r))

	return err
}

func settlementOwner(r *web.Request, firmID, id int64) (settlementRef, error) {
	row, err := db.SelectOne[settlementRef](r, `SELECT s.title_id, t.kind FROM finance_title_settlements s
		JOIN finance_titles t ON t.firm_id = s.firm_id AND t.id = s.title_id WHERE s.firm_id = ? AND s.id = ?`, firmID, id)
	if err != nil {
		return row, err
	}

	return row, ensureTitleCaseVisible(r, firmID, row.TitleID)
}

type settlementRef struct {
	TitleID int64  `db:"title_id"`
	Kind    string `db:"kind"`
}

// CancelInput validates POST /erp/financeiro/titulos/{id}/cancelamentos.
type CancelInput struct {
	Reason string `json:"reason"`
}

// CancelTitle handles POST /erp/financeiro/titulos/{id}/cancelamentos.
func CancelTitle(r *web.Request) *web.Response {
	kind, err := cancelTitle(r)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(titlesPath(kind))
}

func cancelTitle(r *web.Request) (string, error) {
	id, kind, err := manageTitle(r)
	if err != nil {
		return "", err
	}
	firmID := tenancy.FirmID(r)
	if err := enforceTitleSod(r, firmID, id); err != nil {
		return "", err
	}
	in, err := r.Bind[CancelInput]()
	if err != nil {
		return "", err
	}
	if err := checkCancelReason(in.Reason); err != nil {
		return "", err
	}

	return kind, svc.CancelTitle(r, firmID, id, strings.TrimSpace(in.Reason), models.CurrentUser(r).ID)
}

func checkCancelReason(reason string) error {
	if strings.TrimSpace(reason) == "" || utf8.RuneCountInString(reason) > 160 {
		return httperr.Field("reason", "Informe o motivo do cancelamento (até 160 caracteres).")
	}

	return nil
}
