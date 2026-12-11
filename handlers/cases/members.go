package cases

import (
	"slices"

	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// MemberInput names the member to put on a sealed case's allow-list.
type MemberInput struct {
	UserID int64 `json:"user_id"`
}

// Authorize sends guests to the login page before the form is validated.
func (MemberInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// MemberMeta is a member change: the member's id, never a name.
type MemberMeta struct {
	UserID int64 `json:"user_id"`
}

// sealedCase is a sealed case the member may see. An unsealed case has no
// allow-list to manage, so it is a 404 too.
func sealedCase(r *web.Request) (*models.LegalCase, error) {
	row, err := routeCase(r)
	if err != nil {
		return nil, err
	}
	if !row.IsSealed {
		return nil, auth.DenyAsNotFound()
	}

	return row, nil
}

// manageable is the sealed case whose allow-list the member may change.
func manageable(r *web.Request) (*models.LegalCase, error) {
	row, err := sealedCase(r)
	if err == nil {
		err = auth.Authorize(r, policies.ManageCaseMembers(row))
	}

	return row, err
}

// AddMember grants a firm member access to a sealed case.
func AddMember(r *web.Request) *web.Response {
	row, err := manageable(r)
	var in MemberInput
	if err == nil {
		in, err = r.Validate[MemberInput]()
	}
	if err != nil {
		return web.Fail(err)
	}
	if refusal := grant(r, row, in.UserID); refusal != nil {
		return refusal
	}

	return web.Back().With("status", "Acesso ao processo sigiloso concedido.")
}

func grant(r *web.Request, row *models.LegalCase, userID int64) *web.Response {
	active, err := team.IsActiveMember(r, tenancy.FirmID(r), userID)
	if err == nil && !active {
		return web.Invalid("user_id", "Selecione um membro ativo do escritório.")
	}
	actor := models.CurrentUser(r).ID
	if err == nil {
		err = legalcase.AddMember(r, row.FirmID, row.ID, userID, &actor)
	}
	if err == nil {
		err = record(r, row, actor, "legal_case.member_added", MemberMeta(MemberInput{UserID: userID}))
	}
	if err != nil {
		return web.Fail(err)
	}

	return nil
}

// RemoveMember withdraws a member's access. The last member cannot go: nobody
// could open the case afterwards.
func RemoveMember(r *web.Request) *web.Response {
	row, err := manageable(r)
	var userID int64
	if err == nil {
		userID, err = r.PathInt("user_id")
	}
	if err != nil {
		return web.Fail(err)
	}
	if refusal := removal(r, row, userID); refusal != nil {
		return refusal
	}

	return web.Back().With("status", "Acesso ao processo sigiloso removido.")
}

// removal deletes the member's allow-list row, or says why it cannot.
func removal(r *web.Request, row *models.LegalCase, userID int64) *web.Response {
	members, err := legalcase.Members(r, row.ID)
	if err != nil {
		return web.Fail(err)
	}
	target := slices.IndexFunc(members, func(m models.CaseMember) bool { return m.UserID == userID })
	if target < 0 {
		return web.Fail(auth.DenyAsNotFound())
	}
	if len(members) <= 1 {
		return web.Invalid("user_id", "O processo sigiloso precisa de pelo menos um membro autorizado.")
	}
	if err := drop(r, row, &members[target]); err != nil {
		return web.Fail(err)
	}

	return nil
}

func drop(r *web.Request, row *models.LegalCase, member *models.CaseMember) error {
	if err := model.Delete(r, member); err != nil {
		return err
	}

	return record(r, row, models.CurrentUser(r).ID, "legal_case.member_removed", MemberMeta{UserID: member.UserID})
}
