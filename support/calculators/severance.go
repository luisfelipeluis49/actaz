package calculators

import "time"

// Labour severance (verbas rescisórias, #69, ADR 0070): dismissal without just
// cause, with the notice paid in cash. Each rule is a reading still pending the
// legal round in #81, shown to the user as an explicit assumption:
//   - the notice grows by 3 days for each full year after the first (Lei
//     12.506/2011), capped at 90 days;
//   - the indemnified notice moves the end of the service period forward for the
//     13º and vacation counts (CLT art. 487 §1, read as projecting the end);
//   - the 15-day fraction rule (Lei 4.090/1962 art. 1º §1º) applies to the 13º
//     and to vacation months alike;
//   - the balance of salary uses a 30-day commercial month, capping the day at 30;
//   - no unpaid ("vencidas") vacation and no variable pay are included.
const (
	NoticeBaseDays         int64 = 30
	NoticeExtraDaysPerYear int64 = 3
	NoticeMaxDays          int64 = 90
	FGTSFinePercent        int64 = 40
	MaxServiceYears        int64 = 60
	// FractionThresholdDays is the part of a month that counts as a full month.
	FractionThresholdDays int64 = 15
)

// Keys the frontend translates; each item's Quantity is in its Unit.
const (
	KeySaldo     = "saldo_salario"
	KeyAviso     = "aviso_previo"
	KeyDecimo    = "decimo_terceiro"
	KeyFerias    = "ferias_proporcionais"
	KeyTerco     = "terco_ferias"
	KeyMultaFGTS = "multa_fgts"
)

// SeveranceInput is what the member types.
type SeveranceInput struct {
	Salary      int64 // monthly base salary in cents
	Admission   time.Time
	Dismissal   time.Time
	FGTSBalance int64 // from the Caixa statement, in cents; zero when unknown
}

// SeveranceItem is one line of the result.
type SeveranceItem struct {
	Key      string `json:"key"`
	Quantity int64  `json:"quantity"`
	Unit     string `json:"unit"`
	Amount   int64  `json:"amount"`
}

// SeveranceResult is the full breakdown.
type SeveranceResult struct {
	Salary              int64           `json:"salary"`
	Admission           string          `json:"admission"`
	Dismissal           string          `json:"dismissal"`
	ProjectedEnd        string          `json:"projected_end"`
	FullYears           int64           `json:"full_years"`
	NoticeDays          int64           `json:"notice_days"`
	ThirteenthMonths    int64           `json:"thirteenth_months"`
	VacationPeriodStart string          `json:"vacation_period_start"`
	VacationMonths      int64           `json:"vacation_months"`
	FGTSBalance         int64           `json:"fgts_balance"`
	Items               []SeveranceItem `json:"items"`
	Total               int64           `json:"total"`
}

// CompletedYears counts whole years of service, only anniversaries that
// already happened.
func CompletedYears(start, end time.Time) int64 {
	years := int64(end.Year() - start.Year())
	for years > 0 && AddMonthsClamped(start, years*12).After(end) {
		years--
	}

	return max(years, 0)
}

// MonthsCounted is the number of months in start..=end that count under the
// 15-day rule: a calendar month counts when at least 15 of its days fall inside
// the period. A full month always counts.
func MonthsCounted(start, end time.Time) int64 {
	if start.After(end) {
		return 0
	}
	count := int64(0)
	for cursor := firstOfMonth(start); !cursor.After(end); cursor = cursor.AddDate(0, 1, 0) {
		from, to := laterOf(cursor, start), earlierOf(cursor.AddDate(0, 1, -1), end)
		if DaysBetween(from, to)+1 >= FractionThresholdDays {
			count++
		}
	}

	return count
}

func firstOfMonth(d time.Time) time.Time {
	return time.Date(d.Year(), d.Month(), 1, 0, 0, 0, 0, time.UTC)
}

func laterOf(a, b time.Time) time.Time {
	if a.Before(b) {
		return b
	}

	return a
}

func earlierOf(a, b time.Time) time.Time {
	if a.After(b) {
		return b
	}

	return a
}

// NoticeDays is 30 days plus 3 for each full year after the first, to 90.
func NoticeDays(fullYears int64) int64 {
	extra := min(max(fullYears-1, 0)*NoticeExtraDaysPerYear, NoticeMaxDays-NoticeBaseDays)

	return NoticeBaseDays + extra
}

// share is salary × numerator / denominator, rounded half-up to cents.
func share(salary, numerator, denominator int64) (int64, error) {
	v, ok := toInt64(divRound(mul(w(salary), w(numerator)), w(denominator)))
	if !ok {
		return 0, Error{"salary", "overflow"}
	}

	return v, nil
}

// Severance computes the termination pay.
func Severance(in SeveranceInput) (SeveranceResult, error) {
	var zero SeveranceResult
	salary, err := CheckAmount("salary", in.Salary)
	if err != nil {
		return zero, err
	}
	if in.FGTSBalance < 0 || in.FGTSBalance > MaxAmountCents {
		return zero, Error{"fgts_balance", "amount"}
	}
	if in.Admission.After(in.Dismissal) {
		return zero, Error{"dismissal", "order"}
	}
	years := CompletedYears(in.Admission, in.Dismissal)
	if years > MaxServiceYears {
		return zero, Error{"dismissal", "period"}
	}
	in.Salary = salary

	return severanceFor(in, years)
}

func severanceFor(in SeveranceInput, years int64) (SeveranceResult, error) {
	notice := NoticeDays(years)
	end := in.Dismissal.AddDate(0, 0, int(notice))
	thirteenth := thirteenthMonths(in.Admission, end, in.Dismissal.Year())
	vacationStart := AddMonthsClamped(in.Admission, 12*CompletedYears(in.Admission, end))
	vacation := min(MonthsCounted(vacationStart, end), 12)
	items, err := severanceItems(in, notice, thirteenth, vacation)
	if err != nil {
		return SeveranceResult{}, err
	}

	return SeveranceResult{
		Salary: in.Salary, Admission: ISODate(in.Admission), Dismissal: ISODate(in.Dismissal),
		ProjectedEnd: ISODate(end), FullYears: years, NoticeDays: notice, ThirteenthMonths: thirteenth,
		VacationPeriodStart: ISODate(vacationStart), VacationMonths: vacation, FGTSBalance: in.FGTSBalance,
		Items: items, Total: totalOf(items),
	}, nil
}

func totalOf(items []SeveranceItem) int64 {
	total := int64(0)
	for _, item := range items {
		total += item.Amount
	}

	return total
}

// thirteenthMonths counts the 13º avos from admission (or 1 January) to the
// projected end of the notice. When the notice crosses into the next year, the
// dismissal year is counted to 31 December and the next year's avos are added
// from 1 January.
func thirteenthMonths(admission, end time.Time, firstYear int) int64 {
	months := int64(0)
	for year := firstYear; ; year++ {
		yearStart := time.Date(year, 1, 1, 0, 0, 0, 0, time.UTC)
		yearEnd := time.Date(year, 12, 31, 0, 0, 0, 0, time.UTC)
		months += MonthsCounted(laterOf(admission, yearStart), earlierOf(end, yearEnd))
		if year >= end.Year() {
			return months
		}
	}
}

// itemSpec is one line before its amount: base × num / den.
type itemSpec struct {
	key, unit string
	quantity  int64
	base      int64
	num, den  int64
}

// itemSpecs lists the five lines computed as a share. Salary days are the day
// of the dismissal month on a 30-day commercial month.
func itemSpecs(in SeveranceInput, notice, thirteenth, vacation int64) []itemSpec {
	days := min(int64(in.Dismissal.Day()), NoticeBaseDays)

	return []itemSpec{
		{KeySaldo, "days", days, in.Salary, days, NoticeBaseDays},
		{KeyAviso, "days", notice, in.Salary, notice, NoticeBaseDays},
		{KeyDecimo, "months", thirteenth, in.Salary, thirteenth, 12},
		{KeyFerias, "months", vacation, in.Salary, vacation, 12},
		{KeyMultaFGTS, "percent", FGTSFinePercent, in.FGTSBalance, FGTSFinePercent, 100},
	}
}

// severanceItems builds the six lines; the vacation third is a third of the
// vacation line.
func severanceItems(in SeveranceInput, notice, thirteenth, vacation int64) ([]SeveranceItem, error) {
	spec := itemSpecs(in, notice, thirteenth, vacation)
	items := make([]SeveranceItem, 0, len(spec)+1)
	for _, l := range spec {
		amount, err := share(l.base, l.num, l.den)
		if err != nil {
			return nil, err
		}
		items = append(items, SeveranceItem{l.key, l.quantity, l.unit, amount})
	}
	third, err := vacationThird(items[3].Amount)
	if err != nil {
		return nil, err
	}

	return withThird(items, SeveranceItem{KeyTerco, vacation, "months", third}), nil
}

// withThird puts the vacation third after the vacation line, the order of the
// Rust result.
func withThird(items []SeveranceItem, third SeveranceItem) []SeveranceItem {
	ordered := append([]SeveranceItem{}, items[:4]...)

	return append(ordered, third, items[4])
}

func vacationThird(vacation int64) (int64, error) {
	v, ok := toInt64(divRound(w(vacation), w(3)))
	if !ok {
		return 0, Error{"salary", "overflow"}
	}

	return v, nil
}
