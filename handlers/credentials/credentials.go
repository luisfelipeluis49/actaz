// Package credentials serves the court portal credentials vault (Jurídico >
// Cofre, #28). Pages only ever receive a credential's label (portal, court,
// case). Login, password and notes stay encrypted and are read through the
// reveal endpoint alone.
package credentials

import (
	"cmp"
	"slices"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const (
	subjectCredential = "CourtCredential"
	indexPath         = "/erp/juridico/cofre"
)

// Index lists the credentials the member may know about, labels only.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewCredentials()); err != nil {
		return web.Fail(err)
	}
	page, err := buildIndex(r)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, page)
}

func buildIndex(r *web.Request) (pages.Credentials, error) {
	rows, err := visibleCredentials(r)
	if err != nil {
		return pages.Credentials{}, err
	}
	cases, err := caseChoices(r)
	if err != nil {
		return pages.Credentials{}, err
	}
	members, err := team.Members(r, tenancy.FirmID(r))
	if err != nil {
		return pages.Credentials{}, err
	}

	return pages.Credentials{
		Firm: *tenancy.CurrentFirm(r), Credentials: labelRows(rows, cases, namesOf(members)), Cases: cases,
		Members: choicesOf(members), CanManage: tenancy.Can(r, policies.PermissionCredentialsManage),
	}, nil
}

func namesOf(members []team.MemberOption) map[int64]string {
	names := map[int64]string{}
	for _, m := range members {
		names[m.ID] = m.Name
	}

	return names
}

// visibleCredentials is the firm's credentials: unlinked ones and those of cases
// the member can see.
func visibleCredentials(r *web.Request) ([]models.CourtCredential, error) {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return nil, err
	}
	visible, args := viewer.VisibleCaseIDs(r)

	return model.Query[models.CourtCredential]().WhereEq("firm_id", viewer.FirmID).
		WhereRaw("(legal_case_id IS NULL OR legal_case_id IN ("+visible+"))", args...).
		OrderBy("portal_name").OrderBy("id").Get(r)
}

func caseChoices(r *web.Request) ([]pages.Choice, error) {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return nil, err
	}
	options, err := viewer.VisibleCases(r)
	choices := make([]pages.Choice, 0, len(options))
	for _, o := range options {
		choices = append(choices, pages.Choice{ID: o.ID, Title: o.Title})
	}

	return choices, err
}

func choicesOf(members []team.MemberOption) []pages.Choice {
	choices := make([]pages.Choice, 0, len(members))
	for _, m := range members {
		choices = append(choices, pages.Choice{ID: m.ID, Title: m.Name})
	}
	slices.SortStableFunc(choices, func(a, b pages.Choice) int {
		return cmp.Or(cmp.Compare(strings.ToLower(a.Title), strings.ToLower(b.Title)), cmp.Compare(a.ID, b.ID))
	})

	return choices
}

func labelRows(rows []models.CourtCredential, cases []pages.Choice, members map[int64]string) []pages.CredentialRow {
	titles := map[int64]string{}
	for _, c := range cases {
		titles[c.ID] = c.Title
	}
	out := make([]pages.CredentialRow, 0, len(rows))
	for _, c := range rows {
		out = append(out, pages.CredentialRow{
			ID: c.ID, PortalName: c.PortalName, CourtRef: c.CourtRef, LegalCaseID: c.LegalCaseID,
			CaseTitle: nameOf(titles, c.LegalCaseID), HolderUserID: c.HolderUserID, HolderName: nameOf(members, c.HolderUserID),
			CreatedByName: nameOf(members, c.CreatedByID), UpdatedAt: c.UpdatedAt,
		})
	}

	return out
}

func nameOf(names map[int64]string, id *int64) *string {
	if id == nil {
		return nil
	}
	name, ok := names[*id]
	if !ok {
		return nil
	}

	return &name
}

// find loads a credential the member may know about; anything else is a 404.
func find(r *web.Request) (models.CourtCredential, error) {
	var none models.CourtCredential
	row, err := model.Query[models.CourtCredential]().Scope(tenancy.InCurrentFirm[models.CourtCredential](r)).FromRoute(r, "id")
	if err != nil {
		return none, err
	}

	return row, nil
}

// checkedLink validates the optional case link (one message for another firm's
// and for a hidden sealed case) and normalizes the court reference.
func checkedLink(r *web.Request, form CredentialForm) (*string, *web.Response) {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return nil, web.Fail(auth.Deny("Seu usuário não pertence a este escritório."))
	}
	if form.LegalCaseID != nil {
		visible, err := viewer.CanViewCase(r, *form.LegalCaseID)
		if err != nil {
			return nil, web.Fail(err)
		}
		if !visible {
			return nil, web.Invalid("legal_case_id", "Selecione um processo do escritório.")
		}
	}

	return normalizedCourtRef(form.CourtRef)
}

func normalizedCourtRef(value *string) (*string, *web.Response) {
	if value == nil || strings.TrimSpace(*value) == "" {
		return nil, nil
	}
	parsed, ok := courtref.Parse(*value)
	code, coded := parsed.Code()
	if !ok || !coded {
		return nil, web.Invalid("court_ref", "Informe o tribunal no formato J.TR do número CNJ (ex.: 8.26 para o TJSP).")
	}

	return &code, nil
}

// checkedHolder requires the holder to be an active member of the firm.
func checkedHolder(r *web.Request, holder *int64) *web.Response {
	if holder == nil {
		return nil
	}
	active, err := team.IsActiveMember(r, tenancy.FirmID(r), *holder)
	if err != nil {
		return web.Fail(err)
	}
	if !active {
		return web.Invalid("holder_user_id", "Selecione um membro ativo do escritório.")
	}

	return nil
}

func record(r *web.Request, action string, id int64, metadata any) error {
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	_, err := models.RecordActivity(r, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: action, SubjectType: subjectCredential, SubjectID: &id, Metadata: metadata,
	})

	return err
}

// CreatedMeta is what the creation log keeps: the case link only, never a value.
type CreatedMeta struct {
	LegalCaseID *int64 `json:"legal_case_id"`
}

// UpdatedMeta names the changed fields, never their values.
type UpdatedMeta struct {
	Fields []string `json:"fields"`
}
