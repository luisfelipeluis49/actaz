// Package crmproposals implements CRM fee proposal terms, review calculations,
// issuance snapshots, expiration, acceptance/rejection, and version revisions.
package crmproposals

import (
	"context"
	"encoding/json"
	"slices"
	"strings"
	"unicode/utf8"

	"go.laravel.com/crypt"

	"github.com/luisfelipeluis49/actaz/support/fees"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/oab"
)

// DefaultValidity and MaxValidity bound proposal validity in calendar days.
const (
	DefaultValidity       = 15
	MaxValidity           = 3650
	requiredTermsCitation = "CED, art. 48, § 1º; EOAB, arts. 22–24-A"
)

// ProposalTerms holds the encrypted fee and clause terms of a proposal or template.
type ProposalTerms struct {
	Fee                   fees.Input `json:"fee"`
	Object                string     `json:"object"`
	Scope                 *string    `json:"scope"`
	Instance              string     `json:"instance"`
	Payment               string     `json:"payment"`
	ExpensesIncluded      *bool      `json:"expenses_included"`
	CourtCostsIncluded    *bool      `json:"court_costs_included"`
	Settlement            string     `json:"settlement"`
	Sucumbencia           string     `json:"sucumbencia"`
	AdjustmentTermination string     `json:"adjustment_termination"`
	ValidityDays          *int       `json:"validity_days"`
	ServiceUF             *string    `json:"service_uf"`
	MinimumID             *int64     `json:"minimum_id"`
}

// DefaultTerms returns the baseline terms for a new draft proposal.
func DefaultTerms() ProposalTerms {
	days := DefaultValidity

	return ProposalTerms{
		Sucumbencia:  "Os honorários de sucumbência pertencem ao advogado, salvo ajuste expresso em contrário.",
		ValidityDays: &days,
	}
}

// ValidateSize checks clause length limits and service_uf validity.
func (t ProposalTerms) ValidateSize() error {
	for _, clause := range []string{t.Object, t.Instance, t.Payment, t.Settlement, t.Sucumbencia, t.AdjustmentTermination} {
		if utf8.RuneCountInString(clause) > 4000 {
			return httperr.Field("terms", "Use até 4.000 caracteres por cláusula.")
		}
	}
	if t.ServiceUF != nil && !slices.Contains(oab.Sections, *t.ServiceUF) {
		return httperr.Field("terms", "Selecione uma UF válida.")
	}

	return nil
}

// CheckRequired appends blocking findings for any missing statutory clause or party detail.
func (t ProposalTerms) CheckRequired(parties Parties, assessment *fees.Assessment) {
	for _, c := range t.requiredChecks(parties) {
		if c.missing {
			assessment.AddFinding(fees.Block, c.code, c.msg, requiredTermsCitation)
		}
	}
	if t.ValidityDays == nil || *t.ValidityDays < 1 || *t.ValidityDays > MaxValidity {
		assessment.AddFinding(fees.Block, "validity_days", "Informe a validade entre 1 e 3.650 dias corridos.", "CC, arts. 132, 427 e 428")
	}
}

type requiredCheck struct {
	missing bool
	code    string
	msg     string
}

func (t ProposalTerms) requiredChecks(parties Parties) []requiredCheck {
	return []requiredCheck{
		{strings.TrimSpace(parties.Client) == "", "client", "Informe o nome do cliente no cadastro do contato."},
		{parties.OAB == nil, "oab", "Cadastre a inscrição ativa na OAB do advogado responsável."},
		{strings.TrimSpace(t.Object) == "", "object", "Descreva o objeto da proposta."},
		{t.scopeMissing(), "scope", "Informe o alcance do patrocínio e, quando limitada, a instância."},
		{strings.TrimSpace(t.Payment) == "", "payment", "Informe as condições de pagamento."},
		{t.ExpensesIncluded == nil, "expenses", "Indique se as despesas estão incluídas."},
		{t.CourtCostsIncluded == nil, "court_costs", "Indique se as custas judiciais estão incluídas."},
		{strings.TrimSpace(t.Settlement) == "", "settlement", "Descreva o efeito de um acordo sobre os honorários."},
		{strings.TrimSpace(t.Sucumbencia) == "", "sucumbencia", "Preencha a cláusula de sucumbência."},
		{strings.TrimSpace(t.AdjustmentTermination) == "", "adjustment_termination", "Preencha a cláusula de reajuste e rescisão."},
	}
}

func (t ProposalTerms) scopeMissing() bool {
	if t.Scope == nil {
		return true
	}
	if *t.Scope == "specific" {
		return strings.TrimSpace(t.Instance) == ""
	}

	return *t.Scope != "all"
}

// EncryptJSON marshals v as JSON and encrypts it with the application key.
func EncryptJSON(ctx context.Context, v any) (string, error) {
	enc, err := crypt.From(ctx)
	if err != nil {
		return "", err
	}

	return enc.Encrypt(v)
}

// DecryptTerms decrypts an encrypted ProposalTerms payload, applying defaults for omitted keys.
func DecryptTerms(ctx context.Context, payload string) (ProposalTerms, error) {
	terms := DefaultTerms()
	err := DecryptJSON(ctx, payload, &terms)

	return terms, err
}

// DecryptJSON decrypts payload and unmarshals its JSON into dst.
func DecryptJSON(ctx context.Context, payload string, dst any) error {
	enc, err := crypt.From(ctx)
	if err != nil {
		return err
	}
	raw, err := enc.DecryptString(payload)
	if err != nil {
		return err
	}

	return json.Unmarshal([]byte(raw), dst)
}
