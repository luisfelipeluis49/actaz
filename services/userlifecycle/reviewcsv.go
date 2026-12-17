package userlifecycle

import (
	"context"
	"strconv"
	"strings"
)

const csvHeader = "membro_id,usuario_id,nome,email,status,perfil,ultimo_acesso,dormente,privilegio_elevado,conflitos_sod,permissoes\n"

// ReviewCSV is the access review as CSV, with spreadsheet formulas neutralised.
func ReviewCSV(ctx context.Context, firmID int64) (string, error) {
	review, err := BuildReview(ctx, firmID)
	if err != nil {
		return "", err
	}

	var out strings.Builder
	out.WriteString(csvHeader)
	for _, m := range review.Members {
		out.WriteString(csvLine(m))
	}

	return out.String(), nil
}

func csvLine(m ReviewMember) string {
	last := "nunca"
	if m.LastAccessedAt != nil {
		last = *m.LastAccessedAt
	}

	cells := []string{
		strconv.FormatInt(m.MembershipID, 10), strconv.FormatInt(m.UserID, 10),
		csvCell(m.Name), csvCell(m.Email), csvCell(m.Status), csvCell(m.ProfileLabel), csvCell(last),
		yesNo(m.IsDormant), yesNo(m.IsOverPrivileged),
		csvCell(strings.Join(m.SodConflicts, "; ")), csvCell(strings.Join(m.Permissions, "; ")),
	}

	return strings.Join(cells, ",") + "\n"
}

func yesNo(v bool) string {
	if v {
		return "sim"
	}

	return "nao"
}

func csvCell(value string) string {
	if value != "" && strings.ContainsRune("=+-@\t\r", rune(value[0])) {
		value = "'" + value
	}

	return `"` + strings.ReplaceAll(value, `"`, `""`) + `"`
}
