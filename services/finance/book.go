package finance

import (
	"context"
	"math"
	"math/big"
	"strconv"
	"strings"

	"go.laravel.com/db"
)

// Book returns the cash-book summary grouped by category and direction.
func Book(ctx context.Context, firmID int64, from, until string) ([]BookRow, error) {
	rows, err := db.Select[BookRow](ctx, `SELECT c.code AS category_code, c.name AS category_name, e.direction,
		SUM(e.amount_cents)::text AS total_cents
		FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
		WHERE e.firm_id = ? AND e.occurred_on >= (? || '-01')::date
		  AND e.occurred_on < ((? || '-01')::date + INTERVAL '1 month')
		  AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal')
		GROUP BY c.code, c.name, e.direction ORDER BY c.name, e.direction`, firmID, from, until)
	if rows == nil {
		rows = []BookRow{}
	}

	return rows, err
}

// ParseBRLCents parses a strict pt-BR amount string into integer cents.
func ParseBRLCents(value string) (int64, bool) {
	value = strings.TrimSpace(value)
	reaisStr, centsStr, hasComma := strings.Cut(value, ",")
	if (hasComma && centsStr == "") || len(centsStr) > 2 || !allDigits(centsStr) {
		return 0, false
	}
	digits, ok := parseReaisDigits(reaisStr)
	if !ok || digits == "" {
		return 0, false
	}

	return combineReaisCents(digits, centsStr)
}

func combineReaisCents(digits, centsStr string) (int64, bool) {
	reais, err := strconv.ParseInt(digits, 10, 64)
	if err != nil || reais > math.MaxInt64/100 {
		return 0, false
	}
	cents, ok := parseCentsPart(centsStr)
	if !ok || reais*100 > math.MaxInt64-cents {
		return 0, false
	}

	return reais*100 + cents, true
}

func parseReaisDigits(reais string) (string, bool) {
	if allDigits(reais) {
		return reais, true
	}
	groups := strings.Split(reais, ".")
	if len(groups) < 2 || len(groups[0]) < 1 || len(groups[0]) > 3 || !allDigits(groups[0]) {
		return "", false
	}
	for _, g := range groups[1:] {
		if len(g) != 3 || !allDigits(g) {
			return "", false
		}
	}

	return strings.Join(groups, ""), true
}

func parseCentsPart(centsStr string) (int64, bool) {
	if centsStr == "" {
		return 0, true
	}
	v, err := strconv.ParseInt(centsStr, 10, 64)
	if err != nil {
		return 0, false
	}
	if len(centsStr) == 1 {
		return v * 10, true
	}

	return v, true
}

func allDigits(s string) bool {
	for i := range len(s) {
		if s[i] < '0' || s[i] > '9' {
			return false
		}
	}

	return true
}

// CheckedTotal sums the total_cents of one direction as a decimal string (int128 in Rust; big.Int here).
func CheckedTotal(rows []BookRow, direction string) string {
	total := new(big.Int)
	for _, row := range rows {
		if row.Direction != direction {
			continue
		}
		value, ok := new(big.Int).SetString(row.TotalCents, 10)
		if ok {
			total.Add(total, value)
		}
	}

	return total.String()
}

// AuditExport records that an accountant export file was downloaded.
func AuditExport(ctx context.Context, firmID int64, kind, from, until string, userID int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		if err := LockFirm(ctx, firmID); err != nil {
			return err
		}

		return AuditTx(ctx, firmID, userID, "finance.accountant_export.downloaded", "FinanceExport", &firmID,
			map[string]any{"kind": "accountant_export", "file": kind, "from": from, "until": until})
	})
}
