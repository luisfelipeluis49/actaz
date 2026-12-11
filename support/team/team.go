// Package team changes the lifecycle of a firm's members. Each change runs in
// one transaction that first locks the firm row, so the rules it checks (the
// last team manager must stay active) hold when two managers act at once.
package team

import (
	"context"
	"database/sql"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/probe"
)

// Messages of the lifecycle rules, as the Rust app words them. A change that
// breaks a rule returns one of them as its refusal.
const (
	MsgRemoved   = "Este membro já foi removido do escritório."
	MsgSelf      = "Você não pode suspender a si mesmo do escritório."
	MsgNotActive = "Apenas membros ativos podem ser suspensos."
	MsgLastAdmin = "Não é possível suspender ou remover o último administrador ativo do escritório."
	MsgStale     = "Os dados deste membro foram alterados em outra aba. Atualize a página e tente novamente."
	MsgNotPaused = "Apenas membros suspensos podem ser reativados."
	MsgNoRevive  = "Membros removidos não podem ser reativados."
)

// Change names the membership to change and who changes it. Revision is the
// membership revision the caller saw; a newer one means the change is stale.
type Change struct {
	FirmID      int64
	MemberID    int64
	ActorUserID int64
	Revision    int64
	Reason      string
}

const lockFirmSQL = `SELECT id FROM firms WHERE id = ? FOR UPDATE`

type idRow struct {
	ID int64 `db:"id"`
}

// lockMember locks the firm, then loads the membership with its row locked.
// The firm lock is what serializes two managers acting on each other; the row
// lock keeps the membership from changing under the check.
func lockMember(ctx context.Context, c Change) (models.FirmUser, error) {
	if _, err := db.Select[idRow](ctx, lockFirmSQL, c.FirmID); err != nil {
		return models.FirmUser{}, err
	}

	return model.Query[models.FirmUser]().WhereEq("id", c.MemberID).WhereEq("firm_id", c.FirmID).
		LockForUpdate().First(ctx)
}

// refusalOf turns the result of a revision-checked UPDATE into a refusal: no
// row changed means the membership moved on since the caller read it.
func refusalOf(res sql.Result, err error) (string, error) {
	if err != nil {
		return "", err
	}

	if n, _ := res.RowsAffected(); n == 0 {
		return MsgStale, nil
	}

	return "", nil
}

// otherManagerSQL finds an active member, other than the one changed, whose
// profile can manage the team.
const otherManagerSQL = `SELECT 1 FROM firm_user AS other
	JOIN profile_permission ON profile_permission.profile_id = other.profile_id
	JOIN permissions ON permissions.id = profile_permission.permission_id
	WHERE other.firm_id = ? AND other.id <> ? AND other.active AND other.status = 'ativo'
		AND other.removed_at IS NULL AND permissions.key IN ('adm.users.manage', 'equipe.gerir')`

func hasOtherManager(ctx context.Context, member models.FirmUser) (bool, error) {
	return probe.Exists(ctx, otherManagerSQL, member.FirmID, member.ID)
}
