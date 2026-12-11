package calculators

// PercentageFee is base × percent, rounded half-up to cents. The percent must
// be above zero and at most 100%.
func PercentageFee(base int64, percent Ratio) (int64, error) {
	base, err := CheckAmount("base", base)
	if err != nil {
		return 0, err
	}
	if percent <= 0 || int64(percent) > PPM {
		return 0, Error{"percent", "rate"}
	}
	fee, ok := PortionCents(base, int64(percent))
	if !ok {
		return 0, Error{"base", "overflow"}
	}

	return fee, nil
}

// AmortizationSystem is how the instalments are built.
type AmortizationSystem string

// The two systems.
const (
	// Price keeps the instalment constant (Tabela Price).
	Price AmortizationSystem = "price"
	// SAC keeps the amortization constant.
	SAC AmortizationSystem = "sac"
)

// Installment is one row of a plan.
type Installment struct {
	Number       uint32 `json:"number"`
	Instalment   int64  `json:"instalment"`
	Interest     int64  `json:"interest"`
	Amortization int64  `json:"amortization"`
	Balance      int64  `json:"balance"`
}

// InstallmentPlan is a full schedule.
type InstallmentPlan struct {
	Principal     int64              `json:"principal"`
	Months        uint32             `json:"months"`
	RatePPM       int64              `json:"rate_ppm"`
	System        AmortizationSystem `json:"system"`
	Rows          []Installment      `json:"rows"`
	TotalPaid     int64              `json:"total_paid"`
	TotalInterest int64              `json:"total_interest"`
}

var errOverflow = Error{"principal", "overflow"}

// BuildInstallmentPlan builds the schedule for principal over months at the
// monthly rate. Every interest amount is rounded half-up to cents. Price keeps
// the instalment constant except that the last one absorbs the rounding
// residual; SAC rounds the constant amortization down and gives the last month
// the remainder. In both systems the amortizations add up to the principal and
// the final balance is zero.
func BuildInstallmentPlan(principal int64, months uint32, rate Ratio, system AmortizationSystem) (InstallmentPlan, error) {
	var zero InstallmentPlan
	principal, err := CheckAmount("principal", principal)
	if err != nil {
		return zero, err
	}
	rate, err = CheckMonthlyRate("rate", rate)
	if err != nil {
		return zero, err
	}
	if months < 1 || months > MaxInstallmentMths {
		return zero, Error{"months", "months"}
	}
	fixed, err := priceInstalment(principal, months, rate, system)
	if err != nil {
		return zero, err
	}

	return schedule(principal, months, rate, system, fixed)
}

// priceInstalment is the constant Price payment, PMT = P × i × F / (F − 1) with
// F = (1 + i)^n; zero for SAC. The scale factors cancel: numerator P·i_S·F_S
// over denominator S·(F_S − S).
func priceInstalment(principal int64, months uint32, rate Ratio, system AmortizationSystem) (int64, error) {
	if system != Price {
		return 0, nil
	}
	if rate == 0 {
		return okOrOverflow(toInt64(divRound(w(principal), w(int64(months)))))
	}
	factor := growth(rate, months)
	rateScaled := mul(w(int64(rate)), w(FactorScale/PPM))
	numerator := mul(mul(w(principal), rateScaled), factor)
	if factor == nil {
		return 0, errOverflow
	}
	denominator := mul(w(FactorScale), add(factor, w(-FactorScale)))

	return okOrOverflow(toInt64(divRound(numerator, denominator)))
}

func okOrOverflow(v int64, ok bool) (int64, error) {
	if !ok {
		return 0, errOverflow
	}

	return v, nil
}

func schedule(principal int64, months uint32, rate Ratio, system AmortizationSystem, fixed int64) (InstallmentPlan, error) {
	plan := InstallmentPlan{Principal: principal, Months: months, RatePPM: int64(rate), System: system, Rows: make([]Installment, 0, months)}
	rateScaled := mul(w(int64(rate)), w(FactorScale/PPM))
	constant := principal / int64(months)
	balance := principal
	for number := uint32(1); number <= months; number++ {
		interest, err := okOrOverflow(toInt64(divRound(mul(w(balance), rateScaled), w(FactorScale))))
		if err != nil {
			return InstallmentPlan{}, err
		}
		amortization := amortizationOf(number == months, balance, fixed-interest, constant, system)
		balance -= amortization
		plan.TotalPaid += amortization + interest
		plan.TotalInterest += interest
		plan.Rows = append(plan.Rows, Installment{number, amortization + interest, interest, amortization, balance})
	}

	return plan, nil
}

// amortizationOf is the principal repaid this month: the last month repays the
// balance, Price repays instalment minus interest, SAC repays the constant.
func amortizationOf(last bool, balance, priceShare, constant int64, system AmortizationSystem) int64 {
	switch {
	case last:
		return balance
	case system == Price:
		return priceShare
	default:
		return constant
	}
}
