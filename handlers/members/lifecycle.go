package members

import (
	"strings"

	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/userlifecycle"
	"github.com/luisfelipeluis49/actaz/support/team"
)

// Flash messages of the lifecycle changes. A suspended member loses access on
// their next request: the membership check ends their session and refuses
// their remember-me cookie. No other token exists to revoke yet.
const (
	flashSuspend  = "Membro suspenso. Sessões e tokens de acesso foram revogados imediatamente."
	flashReactive = "Membro reativado. O acesso foi restaurado para novos logins."
	teamPage      = "/adm/users"
)

// refuse answers a business-rule failure on the `member` field.
func refuse(message string) *web.Response { return web.Invalid("member", message) }

// finish answers a change: its refusal, its error, or the redirect to the team page.
func finish(refusal string, err error, flash string) *web.Response {
	switch {
	case err != nil:
		return web.Fail(err)
	case refusal != "":
		return refuse(refusal)
	}

	return web.Redirect(teamPage).With("status", flash)
}

func change(r *web.Request, member models.FirmUser, revision int64, reason string) team.Change {
	return team.Change{
		FirmID: member.FirmID, MemberID: member.ID, ActorUserID: models.CurrentUser(r).ID,
		Revision: revision, Reason: reason,
	}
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

	refusal, err := team.Suspend(r, change(r, member, form.Revision, form.Reason))
	if err == nil && refusal == "" {
		err = afterSuspend(r, member, form.Reason)
	}

	return finish(refusal, err, flashSuspend)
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

	refusal, err := team.Resume(r, change(r, member, form.Revision, ""))
	if err == nil && refusal == "" {
		err = logMemberChange(r, member, "firm_user.reactivated", map[string]any{"membership_id": member.ID})
	}

	return finish(refusal, err, flashReactive)
}

// afterSuspend ends what the suspended member could still do and logs it.
func afterSuspend(r *web.Request, member models.FirmUser, reason string) error {
	if err := userlifecycle.RevokeMemberAccess(r, member.FirmID, member.UserID); err != nil {
		return err
	}

	return logMemberChange(r, member, "firm_user.suspended",
		map[string]any{"membership_id": member.ID, "reason": strings.TrimSpace(reason)})
}

func logMemberChange(r *web.Request, member models.FirmUser, action string, metadata map[string]any) error {
	actor := models.CurrentUser(r).ID
	_, err := models.RecordActivity(r, models.Activity{
		FirmID: &member.FirmID, UserID: &actor, Action: action, SubjectType: "User", SubjectID: &member.UserID,
		Metadata: metadata,
	})

	return err
}
