package cases

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const panelLimit = 50

// allowed reports whether the member passes the ability.
func allowed(ctx context.Context, ability auth.Ability[models.User]) bool {
	return auth.Authorize(ctx, ability) == nil
}

// confidentiality builds the dossier's "Sigilo e credenciais" panel for a case
// the member may see.
func confidentiality(r *web.Request, row *models.LegalCase) (pages.Confidentiality, error) {
	manage := row.IsSealed && allowed(r, policies.ManageCaseMembers(row))
	strict := allowed(r, policies.ManageStrictSeal(row))
	panel := pages.Confidentiality{
		IsSealed: row.IsSealed, ConfidentialityLevel: row.EffectiveConfidentiality(), StrictSeal: row.StrictSeal,
		CanManageStrict: strict, CanManageMembers: manage, BreakGlassRequests: []any{}, SecrecyLiftedOn: row.SecrecyLiftedOn,
		CanLiftSecrecy: allowed(r, policies.LiftSecrecy(row)), CanHandleErasure: tenancy.Can(r, policies.PermissionErasureManage) && allowed(r, policies.ViewCase(row)),
		CanViewCredentials: tenancy.Can(r, policies.PermissionCredentialsView), CanManageCredentials: tenancy.Can(r, policies.PermissionCredentialsManage),
		Views: []pages.ViewLogRow{}, ConfidentialViews: []pages.AccessRow{}, Members: []pages.MemberRow{}, Candidates: []pages.Person{},
		Credentials: []pages.CredentialLabel{},
	}
	needs, err := needsMembership(r, row, strict)
	panel.StrictNeedsMembership = needs

	return filled(r, row, panel, manage, err)
}

// needsMembership: a partner who may manage sealed cases but is not on the
// allow-list cannot switch strict secrecy on.
func needsMembership(r *web.Request, row *models.LegalCase, strict bool) (bool, error) {
	if !row.IsSealed || strict || !tenancy.Can(r, policies.PermissionSealedManage) {
		return false, nil
	}
	member, err := legalcase.IsMember(r, row.ID, models.CurrentUser(r).ID)

	return !member, err
}

// filled adds the lists the member is entitled to.
func filled(r *web.Request, row *models.LegalCase, panel pages.Confidentiality, manage bool, err error) (pages.Confidentiality, error) {
	if err != nil {
		return panel, err
	}
	panel, err = logsAndMembers(r, row, panel, manage)
	if err == nil && panel.CanViewCredentials {
		panel.Credentials, err = credentialLabels(r, row)
	}

	return panel, err
}

// logsAndMembers adds the view log and the allow-list of a sealed case, or the
// open log of a confidential one.
func logsAndMembers(r *web.Request, row *models.LegalCase, panel pages.Confidentiality, manage bool) (pages.Confidentiality, error) {
	var err error
	switch {
	case row.IsSealed:
		panel.Views, err = viewLog(r, row)
		if err == nil {
			panel.Members, err = memberRows(r, row)
		}
		if err == nil && manage {
			panel.Candidates, err = candidatesFor(r, row)
		}
	case row.ConfidentialityLevel == models.LevelConfidential:
		panel.ConfidentialViews, err = openLog(r, row)
	}

	return panel, err
}

func viewLog(ctx context.Context, row *models.LegalCase) ([]pages.ViewLogRow, error) {
	rows, err := db.Select[pages.ViewLogRow](ctx, `SELECT COALESCE(u.name, v.user_pseudonym) AS user_name, v.surface, v.viewed_at
		FROM sealed_case_views v LEFT JOIN users u ON u.id = v.user_id
		WHERE v.firm_id = ? AND v.legal_case_id = ? ORDER BY v.viewed_at DESC, v.id DESC LIMIT ?`, row.FirmID, row.ID, panelLimit)

	return orEmpty(rows), err
}

func openLog(ctx context.Context, row *models.LegalCase) ([]pages.AccessRow, error) {
	rows, err := db.Select[pages.AccessRow](ctx, `SELECT l.id, l.resource_type, l.resource_id, l.legal_case_id,
		COALESCE(u.name, l.user_pseudonym) AS user_name, l.action, l.purpose, l.accessed_at
		FROM confidential_access_logs l LEFT JOIN users u ON u.id = l.user_id
		WHERE l.firm_id = ? AND l.legal_case_id = ? ORDER BY l.accessed_at DESC, l.id DESC LIMIT ?`, row.FirmID, row.ID, panelLimit)

	return orEmpty(rows), err
}

func memberRows(ctx context.Context, row *models.LegalCase) ([]pages.MemberRow, error) {
	rows, err := db.Select[pages.MemberRow](ctx, `SELECT m.user_id, u.name, m.created_at AS added_at
		FROM case_members m JOIN users u ON u.id = m.user_id WHERE m.legal_case_id = ? ORDER BY m.id`, row.ID)

	return orEmpty(rows), err
}

// candidatesFor are the active members not yet on the allow-list.
func candidatesFor(r *web.Request, row *models.LegalCase) ([]pages.Person, error) {
	members, err := legalcase.Members(r, row.ID)
	listed := map[int64]bool{}
	for _, m := range members {
		listed[m.UserID] = true
	}
	people, perr := firmMembers(r)
	out := make([]pages.Person, 0, len(people))
	for _, p := range people {
		if !listed[p.ID] {
			out = append(out, p)
		}
	}
	if err == nil {
		err = perr
	}

	return out, err
}

func credentialLabels(r *web.Request, row *models.LegalCase) ([]pages.CredentialLabel, error) {
	rows, err := model.Query[models.CourtCredential]().WhereEq("firm_id", row.FirmID).WhereEq("legal_case_id", row.ID).OrderBy("portal_name").Get(r)
	labels := make([]pages.CredentialLabel, 0, len(rows))
	for _, c := range rows {
		labels = append(labels, pages.CredentialLabel{ID: c.ID, PortalName: c.PortalName, CourtRef: c.CourtRef})
	}

	return labels, err
}

func orEmpty[T any](rows []T) []T {
	if rows == nil {
		return []T{}
	}

	return rows
}
