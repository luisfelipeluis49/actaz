package finance

import (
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

// TitleInput validates POST /erp/financeiro/titulos.
type TitleInput struct {
	Kind             string  `json:"kind"`
	CategoryID       *int64  `json:"category_id"`
	DefaultAccountID *int64  `json:"default_account_id"`
	ContactID        *int64  `json:"contact_id"`
	LegalCaseID      *int64  `json:"legal_case_id"`
	Description      string  `json:"description"`
	DocumentNumber   *string `json:"document_number"`
	IssuedOn         string  `json:"issued_on"`
	DueOn            string  `json:"due_on"`
	CompetenceMonth  string  `json:"competence_month"`
	AmountBRL        string  `json:"amount_brl"`
	Installments     int16   `json:"installments"`
}

// Rules declares the field rules.
func (t *TitleInput) Rules() validation.Rules {
	return validation.For(t,
		rule.Field(&t.Kind, rule.Required),
		rule.Field(&t.AmountBRL, rule.Required, rule.Max(40)),
	)
}

type titleTargets struct {
	CategoryID       any `json:"category_id"`
	DefaultAccountID any `json:"default_account_id"`
	ContactID        any `json:"contact_id"`
	LegalCaseID      any `json:"legal_case_id"`
}

// CreateTitle handles POST /erp/financeiro/titulos.
func CreateTitle(r *web.Request) *web.Response {
	kind, err := createTitle(r)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(titlesPath(kind))
}

func createTitle(r *web.Request) (string, error) {
	if err := auth.Authorize(r, policies.ManageFinance()); err != nil {
		return "", err
	}
	firmID := tenancy.FirmID(r)
	if err := checkTitleTargets(r, firmID); err != nil {
		return "", err
	}
	in, err := r.Validate[TitleInput]()
	if err != nil {
		return "", err
	}
	title, err := newTitle(r, in)
	if err != nil {
		return "", err
	}
	_, err = svc.CreateTitles(r, firmID, title)

	return in.Kind, err
}

func checkTitleTargets(r *web.Request, firmID int64) error {
	raw, err := r.Bind[titleTargets]()
	if err != nil {
		return err
	}
	for table, value := range map[string]any{"finance_categories": raw.CategoryID, "finance_accounts": raw.DefaultAccountID, "contacts": raw.ContactID} {
		if err := ensureTarget(r, firmID, table, value); err != nil {
			return err
		}
	}

	return checkTitleCase(r, firmID, raw.LegalCaseID)
}

func checkTitleCase(r *web.Request, firmID int64, value any) error {
	id, ok := optionalTarget(value)
	if !ok {
		return nil
	}
	if err := ensureExists(r, firmID, "legal_cases", id); err != nil {
		return err
	}
	_, err := visibleCase(r, id)

	return err
}

func ensureTarget(r *web.Request, firmID int64, table string, value any) error {
	if id, ok := optionalTarget(value); ok {
		return ensureExists(r, firmID, table, id)
	}

	return nil
}

func titleFieldsValid(in TitleInput, cents int64, ok bool) bool {
	installments := in.Installments
	doc := in.DocumentNumber
	return (in.Kind == "pagar" || in.Kind == "receber") && (installments == 1 || (installments >= 2 && installments <= 60)) &&
		strings.TrimSpace(in.Description) != "" && utf8.RuneCountInString(in.Description) <= 140 &&
		(doc == nil || (strings.TrimSpace(*doc) != "" && utf8.RuneCountInString(*doc) <= 40)) &&
		ok && cents > 0 && validDate(in.IssuedOn) && validDate(in.DueOn) && validCompetence(in.CompetenceMonth)
}

func newTitle(r *web.Request, in TitleInput) (svc.NewTitle, error) {
	cents, ok := svc.ParseBRLCents(in.AmountBRL)
	if !titleFieldsValid(in, cents, ok) {
		return svc.NewTitle{}, httperr.Field("amount_brl", "Confira os dados do título e os valores no formato brasileiro.")
	}
	if cents < int64(in.Installments) {
		return svc.NewTitle{}, httperr.Field("installments", "O valor total deve permitir pelo menos R$ 0,01 em cada parcela.")
	}
	category, err := requireID("category_id", in.CategoryID)

	return svc.NewTitle{Kind: in.Kind, CategoryID: category, DefaultAccountID: in.DefaultAccountID, ContactID: in.ContactID,
		LegalCaseID: in.LegalCaseID, Description: strings.TrimSpace(in.Description), DocumentNumber: in.DocumentNumber,
		IssuedOn: in.IssuedOn, DueOn: in.DueOn, CompetenceMonth: in.CompetenceMonth, AmountCents: cents, Installments: in.Installments,
		CreatedBy: tenancy.From(r).Membership.ID, AuditUserID: models.CurrentUser(r).ID}, err
}
