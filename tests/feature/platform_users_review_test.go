package feature_test

import (
	"net/url"
	"strings"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/tests"
)

func confirmReview(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()

	admin.Client().Post("/adm/users/revisao-acessos", url.Values{"notes": {"Revisão trimestral concluída"}}).
		AssertRedirect("/adm/users/revisao-acessos")
	firm.Client.AssertDatabaseHas("access_reviews", db.Values{
		"firm_id": firm.Model.ID, "reviewed_by_user_id": admin.User.ID, "dormant_count": 1,
	})

	if _, err := db.Exec(firm.Client.Context(), `UPDATE access_reviews SET dormant_count = 0 WHERE firm_id = ?`, firm.Model.ID); err == nil {
		t.Fatal("access_reviews must be append-only")
	}
}

func TestAccessReviewDormantDetectionConfirmAndCSV(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer := firm.Admin(), firm.Lawyer()
	ctx := firm.Client.Context()

	_, err := db.Exec(ctx, `UPDATE firm_user SET last_accessed_at = now() - interval '100 days' WHERE id = ?`, lawyer.Membership.ID)
	fatal2(t, err)

	page := admin.Client().Get("/adm/users/revisao-acessos").AssertOK().AssertHeader("Cache-Control", "private, no-store")
	page.AssertInertia("Erp/Adm/AccessReview").AssertProp("report.dormant_count", float64(1))

	confirmReview(t, firm, admin)

	csv := admin.Client().Get("/adm/users/revisao-acessos.csv").AssertOK().AssertHeader("Cache-Control", "private, no-store")
	if !strings.Contains(csv.Body, "membro_id,usuario_id,nome,email") {
		t.Fatalf("csv header missing: %q", csv.Body)
	}
}
