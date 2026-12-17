package finance

import (
	"slices"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	svc "github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// EntryInput validates POST /erp/financeiro/lancamentos.
type EntryInput struct {
	AccountID       *int64 `json:"account_id"`
	CategoryID      *int64 `json:"category_id"`
	AmountBRL       string `json:"amount_brl"`
	Direction       string `json:"direction"`
	OccurredOn      string `json:"occurred_on"`
	CompetenceMonth string `json:"competence_month"`
	Description     string `json:"description"`
	ContactID       *int64 `json:"contact_id"`
	LegalCaseID     *int64 `json:"legal_case_id"`
}

// Rules declares the field rules.
func (e *EntryInput) Rules() validation.Rules {
	return validation.For(e,
		rule.Field(&e.AmountBRL, rule.Required, rule.Max(40)),
		rule.Field(&e.Description, rule.Required, rule.Max(140)),
	)
}

// CreateEntry handles POST /erp/financeiro/lancamentos.
func CreateEntry(r *web.Request) *web.Response {
	if err := createEntry(r); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath)
}

func createEntry(r *web.Request) error {
	if err := auth.Authorize(r, policies.ManageFinance()); err != nil {
		return err
	}
	firmID := tenancy.FirmID(r)
	linkedCase, err := checkBoundTargets(r, firmID)
	if err != nil {
		return err
	}
	entry, err := validEntry(r)
	if err != nil {
		return err
	}
	if err := recordLinkedCase(r, linkedCase); err != nil {
		return err
	}
	_, err = svc.CreateEntry(r, firmID, entry)

	return err
}

func validEntry(r *web.Request) (svc.NewEntry, error) {
	in, err := r.Validate[EntryInput]()
	if err != nil {
		return svc.NewEntry{}, err
	}

	return newEntry(r, in)
}

// entryTargets is the first pass over the body: ids as sent, so a foreign one answers 404 before any 422.
type entryTargets struct {
	AccountID   any `json:"account_id"`
	CategoryID  any `json:"category_id"`
	ContactID   any `json:"contact_id"`
	LegalCaseID any `json:"legal_case_id"`
}

// checkBoundTargets answers 404 for any id outside the firm (or a case the member cannot see) before the value checks.
func checkBoundTargets(r *web.Request, firmID int64) (*models.LegalCase, error) {
	raw, err := r.Bind[entryTargets]()
	if err != nil {
		return nil, err
	}
	if err := ensureTargets(r, firmID, raw); err != nil {
		return nil, err
	}
	id, ok := optionalTarget(raw.LegalCaseID)
	if !ok {
		return nil, nil
	}

	return visibleCase(r, id)
}

func visibleCase(r *web.Request, id int64) (*models.LegalCase, error) {
	found, err := legalcase.FindVisible(r, id)
	if err != nil {
		return nil, err
	}
	if err := auth.Authorize(r, policies.ViewCase(found)); err != nil {
		return nil, httperr.NotFound()
	}

	return found, nil
}

func ensureTargets(r *web.Request, firmID int64, raw entryTargets) error {
	for table, value := range map[string]any{"finance_accounts": raw.AccountID, "finance_categories": raw.CategoryID, "contacts": raw.ContactID} {
		if id, ok := optionalTarget(value); ok {
			if err := ensureExists(r, firmID, table, id); err != nil {
				return err
			}
		}
	}

	return nil
}

func recordLinkedCase(r *web.Request, found *models.LegalCase) error {
	if found == nil {
		return nil
	}

	return legalcase.RecordView(r, found, models.CurrentUser(r).ID, "finance_entry_link")
}

func newEntry(r *web.Request, in EntryInput) (svc.NewEntry, error) {
	cents, ok := svc.ParseBRLCents(in.AmountBRL)
	if !ok || cents <= 0 || !slices.Contains([]string{"entrada", "saida"}, in.Direction) || !validDate(in.OccurredOn) || !validCompetence(in.CompetenceMonth) {
		return svc.NewEntry{}, httperr.Field("amount_brl", "Informe um valor em reais no formato brasileiro e datas válidas.")
	}
	ids, err := entryIDs(in)
	if err != nil {
		return svc.NewEntry{}, err
	}
	account, category, contact, legalCase := ids[0], ids[1], ids[2], ids[3]

	return svc.NewEntry{
		AccountID: *account, CategoryID: *category, AmountCents: cents, Direction: in.Direction, OccurredOn: in.OccurredOn,
		CompetenceMonth: in.CompetenceMonth, Description: strings.TrimSpace(in.Description), ContactID: contact,
		LegalCaseID: legalCase, CreatedBy: tenancy.From(r).Membership.ID, AuditUserID: models.CurrentUser(r).ID,
	}, nil
}

// entryIDs resolves account, category, contact and case ids in that order; the first two are required.
func entryIDs(in EntryInput) ([4]*int64, error) {
	var out [4]*int64
	account, err := requireID("account_id", in.AccountID)
	if err != nil {
		return out, err
	}
	category, err := requireID("category_id", in.CategoryID)
	if err != nil {
		return out, err
	}
	contact, err := optionalID("contact_id", in.ContactID)
	if err != nil {
		return out, err
	}
	legalCase, err := optionalID("legal_case_id", in.LegalCaseID)

	return [4]*int64{&account, &category, contact, legalCase}, err
}

// ReversalInput validates POST /erp/financeiro/lancamentos/{id}/estornos.
type ReversalInput struct {
	Reason     string `json:"reason"`
	OccurredOn string `json:"occurred_on"`
}

// Rules declares the field rules.
func (e *ReversalInput) Rules() validation.Rules {
	return validation.For(e, rule.Field(&e.Reason, rule.Required, rule.Max(160)))
}

// ReverseEntry handles POST /erp/financeiro/lancamentos/{id}/estornos.
func ReverseEntry(r *web.Request) *web.Response {
	if err := reverseEntry(r); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath)
}

func reverseEntry(r *web.Request) error {
	if err := auth.Authorize(r, policies.ManageFinance()); err != nil {
		return err
	}
	firmID := tenancy.FirmID(r)
	id, err := pathID(r, firmID, "finance_entries")
	if err != nil {
		return err
	}
	in, err := r.Validate[ReversalInput]()
	if err != nil {
		return err
	}
	if !validDate(in.OccurredOn) {
		return httperr.Field("occurred_on", "Informe uma data válida.")
	}
	_, err = svc.ReverseEntry(r, firmID, id, strings.TrimSpace(in.Reason), tenancy.From(r).Membership.ID, models.CurrentUser(r).ID, in.OccurredOn)

	return err
}

// TransferInput validates POST /erp/financeiro/transferencias.
type TransferInput struct {
	FromAccountID   *int64 `json:"from_account_id"`
	ToAccountID     *int64 `json:"to_account_id"`
	AmountBRL       string `json:"amount_brl"`
	OccurredOn      string `json:"occurred_on"`
	CompetenceMonth string `json:"competence_month"`
	Description     string `json:"description"`
}

// Rules declares the field rules.
func (t *TransferInput) Rules() validation.Rules {
	return validation.For(t,
		rule.Field(&t.AmountBRL, rule.Required, rule.Max(40)),
		rule.Field(&t.Description, rule.Required, rule.Max(140)),
	)
}

// Transfer handles POST /erp/financeiro/transferencias.
func Transfer(r *web.Request) *web.Response {
	if err := transfer(r); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath)
}

func transfer(r *web.Request) error {
	if err := auth.Authorize(r, policies.ManageFinance()); err != nil {
		return err
	}
	firmID := tenancy.FirmID(r)
	if err := checkTransferTargets(r, firmID); err != nil {
		return err
	}
	in, err := r.Validate[TransferInput]()
	if err != nil {
		return err
	}
	input, err := newTransfer(r, in)
	if err != nil {
		return err
	}
	_, err = svc.Transfer(r, firmID, input)

	return err
}

type transferTargets struct {
	FromAccountID any `json:"from_account_id"`
	ToAccountID   any `json:"to_account_id"`
}

func checkTransferTargets(r *web.Request, firmID int64) error {
	raw, err := r.Bind[transferTargets]()
	if err != nil {
		return err
	}
	for _, value := range []any{raw.FromAccountID, raw.ToAccountID} {
		if id, ok := optionalTarget(value); ok {
			if err := ensureExists(r, firmID, "finance_accounts", id); err != nil {
				return err
			}
		}
	}

	return nil
}

func newTransfer(r *web.Request, in TransferInput) (svc.NewTransfer, error) {
	from, err := requireID("from_account_id", in.FromAccountID)
	if err != nil {
		return svc.NewTransfer{}, err
	}
	to, err := requireID("to_account_id", in.ToAccountID)
	if err != nil {
		return svc.NewTransfer{}, err
	}
	cents, ok := svc.ParseBRLCents(in.AmountBRL)
	if from == to || !ok || cents <= 0 || !validDate(in.OccurredOn) || !validCompetence(in.CompetenceMonth) {
		return svc.NewTransfer{}, httperr.Field("amount_brl", "Selecione contas diferentes, valor em reais válido e datas válidas.")
	}

	return svc.NewTransfer{
		FromAccount: from, ToAccount: to, AmountCents: cents, OccurredOn: in.OccurredOn, CompetenceMonth: in.CompetenceMonth,
		Description: strings.TrimSpace(in.Description), CreatedBy: tenancy.From(r).Membership.ID, AuditUserID: models.CurrentUser(r).ID,
	}, nil
}
