package finance

import (
	"slices"
	"strings"
	"unicode/utf8"

	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

var accountKinds = []string{"banco", "caixa", "transitoria_terceiros"}

var natures = []string{"receita", "despesa", "passivo_terceiros", "retirada_socio", "transferencia", "despesa_pessoal"}

// AccountInput validates POST /erp/financeiro/contas.
type AccountInput struct {
	Kind              string  `json:"kind"`
	Name              string  `json:"name"`
	BankCode          *string `json:"bank_code"`
	Branch            *string `json:"branch"`
	AccountNumber     *string `json:"account_number"`
	OpeningBalanceBRL string  `json:"opening_balance_brl"`
	OpenedOn          string  `json:"opened_on"`
}

// Rules declares the field rules.
func (a *AccountInput) Rules() validation.Rules {
	return validation.For(a,
		rule.Field(&a.Name, rule.Required.Message("Informe o nome da conta."), rule.Max(100)),
	)
}

// CreateAccount handles POST /erp/financeiro/contas.
func CreateAccount(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageFinance()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[AccountInput]()
	if err != nil {
		return web.Fail(err)
	}
	account, err := newAccount(in, models.CurrentUser(r).ID)
	if err != nil {
		return web.Fail(err)
	}
	if _, err := svc.CreateAccount(r, tenancy.FirmID(r), account); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath)
}

func newAccount(in AccountInput, userID int64) (svc.NewAccount, error) {
	cents, ok := svc.ParseBRLCents(in.OpeningBalanceBRL)
	number := cleanNumber(in.AccountNumber)
	if !slices.Contains(accountKinds, in.Kind) || !ok || !validDate(in.OpenedOn) || badNumber(number) {
		return svc.NewAccount{}, httperr.Field("opening_balance_brl", "Confira os dados da conta e informe o saldo no formato brasileiro.")
	}

	return svc.NewAccount{
		Kind: in.Kind, Name: strings.TrimSpace(in.Name), BankCode: in.BankCode, Branch: in.Branch,
		AccountNumber: number, OpeningBalanceCents: cents, OpenedOn: in.OpenedOn, AuditUserID: userID,
	}, nil
}

func cleanNumber(value *string) *string {
	if value == nil || strings.TrimSpace(*value) == "" {
		return nil
	}

	return value
}

func badNumber(number *string) bool {
	if number == nil {
		return false
	}

	return utf8.RuneCountInString(*number) > 80 || strings.Trim(*number, "0123456789") != ""
}

// DeactivateAccount handles PATCH /erp/financeiro/contas/{id}.
func DeactivateAccount(r *web.Request) *web.Response {
	return setActive(r, false, policies.ManageFinance())
}

// ReactivateAccount handles POST /erp/financeiro/contas/{id}/reativar (Administrator only).
func ReactivateAccount(r *web.Request) *web.Response {
	return setActive(r, true, policies.AdministerFinanceAccounts())
}

func setActive(r *web.Request, active bool, ability auth.Ability[models.User]) *web.Response {
	if err := auth.Authorize(r, ability); err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	firmID := tenancy.FirmID(r)
	if err := ensureExists(r, firmID, "finance_accounts", id); err != nil {
		return web.Fail(err)
	}
	if err := svc.SetAccountActive(r, firmID, id, active, models.CurrentUser(r).ID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath)
}
