package members

import (
	"database/sql"
	"errors"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
)

// Messages of the lifecycle changes, as the Rust app words them.
const (
	msgRemoved    = "Este membro já foi removido do escritório."
	msgSelf       = "Você não pode suspender a si mesmo do escritório."
	msgNotActive  = "Apenas membros ativos podem ser suspensos."
	msgLastAdmin  = "Não é possível suspender ou remover o último administrador ativo do escritório."
	msgStale      = "Os dados deste membro foram alterados em outra aba. Atualize a página e tente novamente."
	msgNotPaused  = "Apenas membros suspensos podem ser reativados."
	msgNoRevive   = "Membros removidos não podem ser reativados."
	flashSuspend  = "Membro suspenso. Sessões e tokens de acesso foram revogados imediatamente."
	flashReactive = "Membro reativado. O acesso foi restaurado para novos logins."
	teamPage      = "/adm/users"
)

// refuse answers a business-rule failure on the `member` field.
func refuse(message string) *web.Response { return web.Invalid("member", message) }

// guardSuspend returns the rule the suspension breaks, or "".
func guardSuspend(r *web.Request, member models.FirmUser) (string, error) {
	switch {
	case member.RemovedAt != nil || member.Status == models.MemberRemoved:
		return msgRemoved, nil
	case member.UserID == models.CurrentUser(r).ID:
		return msgSelf, nil
	case member.Status != models.MemberActive:
		return msgNotActive, nil
	}

	lone, err := lastManager(r, member)
	if lone {
		return msgLastAdmin, err
	}

	return "", err
}

// lastManager reports whether no other active member of the firm can manage the team.
func lastManager(r *web.Request, member models.FirmUser) (bool, error) {
	_, err := db.SelectOne[struct {
		One int `db:"one"`
	}](r, `SELECT 1 AS one FROM firm_user AS other
		JOIN profile_permission ON profile_permission.profile_id = other.profile_id
		JOIN permissions ON permissions.id = profile_permission.permission_id
		WHERE other.firm_id = ? AND other.id <> ? AND other.active AND other.status = 'ativo'
			AND other.removed_at IS NULL AND permissions.key IN ('adm.users.manage', 'equipe.gerir') LIMIT 1`,
		member.FirmID, member.ID)

	return errors.Is(err, sql.ErrNoRows), ignoreNoRows(err)
}

func ignoreNoRows(err error) error {
	if errors.Is(err, sql.ErrNoRows) {
		return nil
	}

	return err
}

// Pause suspends a member of the current firm.
func Pause(r *web.Request) *web.Response {
	form, err := r.Validate[Suspend]()
	if err != nil {
		return web.Fail(err)
	}

	member, err := findMember(r)
	if err != nil {
		return web.Fail(err)
	}

	if message, err := guardSuspend(r, member); err != nil || message != "" {
		return refuseOrFail(message, err)
	}

	return change(r, member, form.Revision, `active = false, status = 'suspenso', suspended_at = ?,
		suspended_by_user_id = ?, suspension_reason = ?`, `ativo`, flashSuspend,
		date.Now(r), models.CurrentUser(r).ID, form.Reason)
}

func refuseOrFail(message string, err error) *web.Response {
	if err != nil {
		return web.Fail(err)
	}

	return refuse(message)
}

// guardResume returns the rule the reactivation breaks, or "".
func guardResume(member models.FirmUser) string {
	switch {
	case member.Status == models.MemberRemoved || member.RemovedAt != nil:
		return msgNoRevive
	case member.Status != models.MemberSuspended:
		return msgNotPaused
	}

	return ""
}

// Resume reactivates a suspended member of the current firm.
func Resume(r *web.Request) *web.Response {
	form, err := r.Validate[Revision]()
	if err != nil {
		return web.Fail(err)
	}

	member, err := findMember(r)
	if err != nil {
		return web.Fail(err)
	}

	if message := guardResume(member); message != "" {
		return refuse(message)
	}

	return change(r, member, form.Revision, `active = true, status = 'ativo', suspended_at = NULL,
		suspended_by_user_id = NULL, suspension_reason = NULL`, `suspenso`, flashReactive)
}

// change applies set to the membership if its revision is still the one the
// form carried, and bumps the revision.
func change(r *web.Request, member models.FirmUser, revision int64, set, from, flash string, args ...any) *web.Response {
	args = append(args, date.Now(r), member.ID, member.FirmID, from, revision)

	rows, err := db.Exec(r, `UPDATE firm_user SET `+set+`, revision = revision + 1, updated_at = ?
		WHERE id = ? AND firm_id = ? AND status = ? AND removed_at IS NULL AND revision = ?`, args...)
	if err != nil {
		return web.Fail(err)
	}

	if n, _ := rows.RowsAffected(); n == 0 {
		return refuse(msgStale)
	}

	return web.Redirect(teamPage).With("status", flash)
}
