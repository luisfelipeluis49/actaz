package team

import (
	"context"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/probe"
)

const managerProfileSQL = `SELECT 1 FROM profile_permission
	JOIN permissions ON permissions.id = profile_permission.permission_id
	WHERE profile_permission.profile_id = ? AND permissions.key IN ('adm.users.manage', 'equipe.gerir')`

// ProfileManagesTeam reports whether a profile holds a team-management key.
func ProfileManagesTeam(ctx context.Context, profileID int64) (bool, error) {
	return probe.Exists(ctx, managerProfileSQL, profileID)
}

// EnsureNotLastManager refuses (on the `member` field) a change that would
// leave the firm without an active team manager: the member is one now and no
// other active member is. Call it inside the firm-locked transaction.
func EnsureNotLastManager(ctx context.Context, member models.FirmUser) error {
	if member.Status != models.MemberActive || !member.Active {
		return nil
	}

	manager, err := ProfileManagesTeam(ctx, member.ProfileID)
	if err != nil || !manager {
		return err
	}

	other, err := hasOtherManager(ctx, member)
	if err != nil || other {
		return err
	}

	return httperr.Field("member", MsgLastAdmin)
}
