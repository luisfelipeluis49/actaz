package userlifecycle

import (
	"context"
	"fmt"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sod"
)

// ReviewMember is one row of the periodic access review.
type ReviewMember struct {
	MembershipID      int64    `json:"membership_id"`
	UserID            int64    `json:"user_id"`
	Name              string   `json:"name"`
	Email             string   `json:"email"`
	Status            string   `json:"status"`
	ProfileName       string   `json:"profile_name"`
	ProfileLabel      string   `json:"profile_label"`
	Permissions       []string `json:"permissions"`
	LastAccessedAt    *string  `json:"last_accessed_at"`
	IsDormant         bool     `json:"is_dormant"`
	IsOverPrivileged  bool     `json:"is_over_privileged"`
	OverPrivilegedWhy []string `json:"over_privileged_reasons"`
	SodConflicts      []string `json:"sod_conflicts"`
}

// Review is the access review of a firm.
type Review struct {
	Members              []ReviewMember `json:"members"`
	DormantCount         int            `json:"dormant_count"`
	OverPrivilegedCount  int            `json:"over_privileged_count"`
	DormantDaysThreshold int            `json:"dormant_days_threshold"`
}

type reviewRow struct {
	MembershipID   int64      `db:"membership_id"`
	UserID         int64      `db:"user_id"`
	Name           string     `db:"name"`
	Email          string     `db:"email"`
	Status         string     `db:"status"`
	ProfileName    string     `db:"profile_name"`
	ProfileLabel   *string    `db:"label_pt"`
	LastAccessedAt *time.Time `db:"last_accessed_at"`
	AcceptedAt     *time.Time `db:"accepted_at"`
	CreatedAt      *time.Time `db:"created_at"`
	ProfileID      int64      `db:"profile_id"`
}

const reviewSQL = `SELECT fu.id AS membership_id, fu.user_id, u.name, u.email, fu.status, p.name AS profile_name,
		p.label_pt, fu.last_accessed_at, fu.accepted_at, fu.created_at, fu.profile_id
	FROM firm_user fu JOIN users u ON u.id = fu.user_id LEFT JOIN profiles p ON p.id = fu.profile_id
	WHERE fu.firm_id = ? ORDER BY fu.id`

// BuildReview lists every membership of the firm with its permissions, dormancy
// (no access for 90 days) and over-privilege flags.
func BuildReview(ctx context.Context, firmID int64) (Review, error) {
	rows, err := db.Select[reviewRow](ctx, reviewSQL, firmID)
	if err != nil {
		return Review{}, err
	}

	cutoff := date.Now(ctx).Add(-DormantDays * 24 * time.Hour)
	review := Review{Members: []ReviewMember{}, DormantDaysThreshold: DormantDays}
	for _, row := range rows {
		member, err := reviewMember(ctx, row, cutoff)
		if err != nil {
			return Review{}, err
		}

		review.add(member)
	}

	return review, nil
}

func (r *Review) add(m ReviewMember) {
	r.Members = append(r.Members, m)
	if m.IsDormant {
		r.DormantCount++
	}
	if m.IsOverPrivileged {
		r.OverPrivilegedCount++
	}
}

func reviewMember(ctx context.Context, row reviewRow, cutoff time.Time) (ReviewMember, error) {
	keys, err := permissionKeys(ctx, row.ProfileID)
	if err != nil {
		return ReviewMember{}, err
	}

	member := baseMember(row, keys)
	member.LastAccessedAt = accessStamp(row.LastAccessedAt)
	flagMember(&member, row, cutoff)

	return member, nil
}

func baseMember(row reviewRow, keys []string) ReviewMember {
	conflicts := []string{}
	for _, c := range sod.ProfileConflicts(keys) {
		conflicts = append(conflicts, c.TitlePT)
	}

	member := ReviewMember{
		MembershipID: row.MembershipID, UserID: row.UserID, Name: row.Name, Email: row.Email, Status: row.Status,
		ProfileName: row.ProfileName, ProfileLabel: "—", Permissions: keys, SodConflicts: conflicts,
		OverPrivilegedWhy: []string{},
	}
	if row.ProfileLabel != nil {
		member.ProfileLabel = *row.ProfileLabel
	}

	return member
}

func accessStamp(at *time.Time) *string {
	if at == nil {
		return nil
	}

	stamp := at.UTC().Format(time.RFC3339)

	return &stamp
}

func flagMember(m *ReviewMember, row reviewRow, cutoff time.Time) {
	if m.Status != models.MemberActive {
		return
	}

	anchor := firstTime(row.LastAccessedAt, row.AcceptedAt, row.CreatedAt)
	m.IsDormant = anchor != nil && anchor.Before(cutoff)
	if m.ProfileName == models.ProfileAdministrator {
		m.OverPrivilegedWhy = append(m.OverPrivilegedWhy, "Perfil Administrador com acesso irrestrito")
	}
	if len(m.SodConflicts) > 0 {
		m.OverPrivilegedWhy = append(m.OverPrivilegedWhy,
			fmt.Sprintf("Acumula funções conflitantes (SoD): %d", len(m.SodConflicts)))
	}
	m.IsOverPrivileged = len(m.OverPrivilegedWhy) > 0
}

func firstTime(candidates ...*time.Time) *time.Time {
	for _, c := range candidates {
		if c != nil {
			return c
		}
	}

	return nil
}

func permissionKeys(ctx context.Context, profileID int64) ([]string, error) {
	type keyRow struct {
		Key string `db:"key"`
	}
	rows, err := db.Select[keyRow](ctx, `SELECT permissions.key FROM profile_permission
		JOIN permissions ON permissions.id = profile_permission.permission_id
		WHERE profile_permission.profile_id = ? ORDER BY permissions.key`, profileID)

	keys := []string{}
	for _, row := range rows {
		keys = append(keys, row.Key)
	}

	return keys, err
}

func trimNotes(notes *string) *string {
	if notes == nil || strings.TrimSpace(*notes) == "" {
		return nil
	}

	trimmed := strings.TrimSpace(*notes)

	return &trimmed
}

// ConfirmReview records that a manager reviewed the access list (append-only).
func ConfirmReview(ctx context.Context, firmID, actorID int64, notes *string) (int64, error) {
	review, err := BuildReview(ctx, firmID)
	if err != nil {
		return 0, err
	}

	id, err := db.SelectOne[int64](ctx, `INSERT INTO access_reviews (firm_id, reviewed_by_user_id, reviewed_at, member_count,
		dormant_count, over_privileged_count, notes) VALUES (?, ?, now(), ?, ?, ?, ?) RETURNING id`,
		firmID, actorID, len(review.Members), review.DormantCount, review.OverPrivilegedCount, trimNotes(notes))
	if err != nil {
		return 0, err
	}

	return id, logReview(ctx, firmID, actorID, id, review)
}

func logReview(ctx context.Context, firmID, actorID, id int64, review Review) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: "access_review.confirmed", SubjectType: "AccessReview", SubjectID: &id,
		Metadata: map[string]any{
			"member_count": len(review.Members), "dormant_count": review.DormantCount,
			"over_privileged_count": review.OverPrivilegedCount,
		},
	})

	return err
}
