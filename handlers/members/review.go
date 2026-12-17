package members

import (
	"context"
	"strconv"
	"strings"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/userlifecycle"
	"github.com/luisfelipeluis49/actaz/support/exportguard"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const reviewPath = "/adm/users/revisao-acessos"

type reviewRecord struct {
	ID                  int64     `db:"id"`
	ReviewedByName      *string   `db:"name"`
	ReviewedByUserID    int64     `db:"reviewed_by_user_id"`
	ReviewedAt          time.Time `db:"reviewed_at"`
	MemberCount         int32     `db:"member_count"`
	DormantCount        int32     `db:"dormant_count"`
	OverPrivilegedCount int32     `db:"over_privileged_count"`
	Notes               *string   `db:"notes"`
}

// ReviewIndex handles GET /adm/users/revisao-acessos.
func ReviewIndex(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageMembers()); err != nil {
		return web.Fail(err)
	}

	page, err := reviewPage(r, tenancy.From(r).Firm)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func reviewPage(r *web.Request, firm models.Firm) (pages.AccessReview, error) {
	report, err := userlifecycle.BuildReview(r, firm.ID)
	if err != nil {
		return pages.AccessReview{}, err
	}

	history, err := reviewHistory(r, firm.ID)

	return pages.AccessReview{Firm: firm, Report: report, Reviews: history}, err
}

func reviewHistory(ctx context.Context, firmID int64) ([]pages.ReviewHistoryRow, error) {
	records, err := db.Select[reviewRecord](ctx, `SELECT r.id, u.name, r.reviewed_by_user_id, r.reviewed_at, r.member_count,
		r.dormant_count, r.over_privileged_count, r.notes FROM access_reviews r
		LEFT JOIN users u ON u.id = r.reviewed_by_user_id WHERE r.firm_id = ? ORDER BY r.id DESC LIMIT 20`, firmID)

	rows := make([]pages.ReviewHistoryRow, 0, len(records))
	for _, rec := range records {
		rows = append(rows, pages.ReviewHistoryRow{
			ID: rec.ID, ReviewedByName: reviewerName(rec), ReviewedAt: rec.ReviewedAt.UTC().Format(pages.StampLayout),
			MemberCount: rec.MemberCount, DormantCount: rec.DormantCount, OverPrivilegedCount: rec.OverPrivilegedCount,
			Notes: rec.Notes,
		})
	}

	return rows, err
}

func reviewerName(rec reviewRecord) string {
	if rec.ReviewedByName != nil {
		return *rec.ReviewedByName
	}

	return "Usuário #" + strconv.FormatInt(rec.ReviewedByUserID, 10)
}

// ConfirmReviewForm carries the optional notes of a confirmed review.
type ConfirmReviewForm struct {
	Notes *string `json:"notes"`
}

// Authorize sends guests to the login page; the handler checks the ability.
func (ConfirmReviewForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules limits the notes.
func (f *ConfirmReviewForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Notes, rule.Max(1000)))
}

// ReviewConfirm handles POST /adm/users/revisao-acessos.
func ReviewConfirm(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageMembers()); err != nil {
		return web.Fail(err)
	}

	form, err := r.Validate[ConfirmReviewForm]()
	if err != nil {
		return web.Fail(err)
	}

	if _, err := userlifecycle.ConfirmReview(r, tenancy.FirmID(r), models.CurrentUser(r).ID, form.Notes); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(reviewPath).With("status", "Revisão de acessos confirmada e registrada.")
}

// ReviewCSV handles GET /adm/users/revisao-acessos.csv.
func ReviewCSV(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageMembers()); err != nil {
		return web.Fail(err)
	}

	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	if err := exportguard.Authorize(r, firmID, userID); err != nil {
		return web.Fail(err)
	}

	csv, err := recordedCSV(r, firmID, userID)
	if err != nil {
		return web.Fail(err)
	}

	return web.Text(csv).
		WithHeader("Content-Type", "text/csv; charset=utf-8").
		WithHeader("Content-Disposition", `attachment; filename="revisao-acessos.csv"`).
		WithHeader("Cache-Control", "private, no-store")
}

func recordedCSV(r *web.Request, firmID, userID int64) (string, error) {
	csv, err := userlifecycle.ReviewCSV(r, firmID)
	if err != nil {
		return "", err
	}

	return csv, exportguard.Record(r, firmID, userID, "access_review_csv", strings.Count(csv, "\n")-1)
}
