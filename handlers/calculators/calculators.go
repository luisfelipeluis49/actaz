// Package calculators serves the legal calculators (#69, ADR 0070):
// correction and interest, labour severance, percentage fee and instalments.
// It is pure computation. Each POST renders the page once with the result and
// stores nothing, so no client figure reaches the database or the activity log.
// Results carry financial data, so pages are `private, no-store` with an
// encrypted history.
package calculators

import (
	"errors"
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/policies"
	calc "github.com/luisfelipeluis49/actaz/support/calculators"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// FeeResult is the percentage fee outcome.
type FeeResult struct {
	Base       int64 `json:"base"`
	PercentPPM int64 `json:"percent_ppm"`
	Fee        int64 `json:"fee"`
}

// Index opens the calculators.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.UseCalculators()); err != nil {
		return web.Fail(err)
	}

	return render(r, "correcao", nil)
}

// Correction computes a monetary correction plus interest.
func Correction(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.UseCalculators()); err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[CorrectionForm]()
	if err != nil {
		return web.Fail(err)
	}
	result, err := correct(form)
	if err != nil {
		return asResponse(err)
	}

	return render(r, "correcao", &pages.CalculatorResult{Kind: "correction", Data: result})
}

func correct(form CorrectionForm) (calc.CorrectionResult, error) {
	var in reader
	principal := in.money("principal", form.Principal)
	start, end := in.date("start", form.Start), in.date("end", form.End)
	if in.err != nil {
		return calc.CorrectionResult{}, in.err
	}
	indices, err := parseIndices(form.Indices)
	rate := in.percent("interest_rate", form.InterestRate)
	if err != nil || in.err != nil {
		return calc.CorrectionResult{}, errors.Join(err, in.err)
	}
	mode, err := interestMode(form.InterestMode)
	if err != nil {
		return calc.CorrectionResult{}, err
	}

	return calc.CorrectDebt(principal, start, end, indices, rate, mode)
}

func interestMode(value string) (calc.InterestMode, error) {
	switch strings.TrimSpace(value) {
	case "simple":
		return calc.Simple, nil
	case "compound":
		return calc.Compound, nil
	default:
		return "", refuse("interest_mode", "Escolha juros simples ou compostos.")
	}
}

// Severance computes the labour termination pay.
func Severance(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.UseCalculators()); err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[SeveranceForm]()
	if err != nil {
		return web.Fail(err)
	}
	input, err := severanceInput(form)
	if err != nil {
		return asResponse(err)
	}
	result, err := calc.Severance(input)
	if err != nil {
		return asResponse(err)
	}

	return render(r, "verbas", &pages.CalculatorResult{Kind: "severance", Data: result})
}

func severanceInput(form SeveranceForm) (calc.SeveranceInput, error) {
	var in reader
	input := calc.SeveranceInput{
		Salary:      in.money("salary", form.Salary),
		Admission:   in.date("admission", form.Admission),
		Dismissal:   in.date("dismissal", form.Dismissal),
		FGTSBalance: in.optionalMoney("fgts_balance", form.FGTSBalance),
	}

	return input, in.err
}

// Fee computes a percentage fee.
func Fee(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.UseCalculators()); err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[FeeForm]()
	if err != nil {
		return web.Fail(err)
	}
	result, err := fee(form)
	if err != nil {
		return asResponse(err)
	}

	return render(r, "honorarios", &pages.CalculatorResult{Kind: "fee", Data: result})
}

func fee(form FeeForm) (FeeResult, error) {
	base, err := moneyField("base", form.Base)
	if err != nil {
		return FeeResult{}, err
	}
	percent, err := percentField("percent", form.Percent)
	if err != nil {
		return FeeResult{}, err
	}
	amount, err := calc.PercentageFee(base, percent)

	return FeeResult{Base: base, PercentPPM: int64(percent), Fee: amount}, err
}

// Installments builds a Price or SAC schedule.
func Installments(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.UseCalculators()); err != nil {
		return web.Fail(err)
	}
	form, err := r.Validate[InstallmentForm]()
	if err != nil {
		return web.Fail(err)
	}
	plan, err := plan(form)
	if err != nil {
		return asResponse(err)
	}

	return render(r, "parcelas", &pages.CalculatorResult{Kind: "installments", Data: plan})
}

func plan(form InstallmentForm) (calc.InstallmentPlan, error) {
	var in reader
	principal, rate := in.money("principal", form.Principal), in.percent("rate", form.Rate)
	months, parseErr := strconv.ParseUint(strings.TrimSpace(form.Months), 10, 32)
	if in.err == nil && parseErr != nil {
		in.err = refuse("months", "Informe um número de parcelas entre 1 e 360.")
	}
	system, err := amortization(form.System)
	if in.err != nil || err != nil {
		return calc.InstallmentPlan{}, errors.Join(in.err, err)
	}

	return calc.BuildInstallmentPlan(principal, uint32(months), rate, system)
}

func amortization(value string) (calc.AmortizationSystem, error) {
	switch strings.TrimSpace(value) {
	case "price":
		return calc.Price, nil
	case "sac":
		return calc.SAC, nil
	default:
		return "", refuse("system", "Escolha a Tabela Price ou o SAC.")
	}
}

// render sends the page uncached with an encrypted history: results carry
// financial data.
func render(r *web.Request, tab string, result *pages.CalculatorResult) *web.Response {
	inertia.EncryptHistory(r)

	return pages.Render(r, pages.Calculators{Firm: *tenancy.CurrentFirm(r), Tab: tab, Result: result}).
		WithHeader("Cache-Control", "private, no-store")
}
