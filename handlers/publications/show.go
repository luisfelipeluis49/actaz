package publications

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/oab"
	pubs "github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// purgedText is shown instead of a publication's text once the retention job
// scrubbed it (#105, ADR 0019).
const purgedText = "Texto eliminado: prazo de retenção de 5 anos após o arquivamento definitivo do processo (LGPD)."

// Show renders Erp/Law/Publications/Show and marks the publication seen.
func Show(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewPublications()); err != nil {
		return web.Fail(err)
	}
	row, err := findPublication(r)
	if err != nil {
		return web.Fail(err)
	}
	page, err := showPage(r, &row)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func showPage(r *web.Request, p *models.Publication) (pages.PublicationShow, error) {
	if err := markSeen(r, p); err != nil {
		return pages.PublicationShow{}, err
	}
	cases, err := visibleCases(r)
	if err != nil {
		return pages.PublicationShow{}, err
	}
	linked, err := linkedCase(r, p, cases)
	if err != nil {
		return pages.PublicationShow{}, err
	}
	page := pages.PublicationShow{
		Firm: *tenancy.CurrentFirm(r), LinkedCase: linked, Cases: []pages.PublicationCase{}, Deadlines: []pages.LinkedDeadline{},
		Members: []team.MemberOption{}, CanManage: tenancy.Can(r, models.PermissionPublicationsManage),
	}
	page.CanCreateDeadline = page.CanManage && tenancy.Can(r, policies.PermissionCasesManage)

	return withDetails(r, p, cases, page)
}

func markSeen(ctx context.Context, p *models.Publication) error {
	if p.SeenAt != nil {
		return nil
	}

	return model.Update(ctx, p, map[string]any{"seen_at": date.Now(ctx).UTC()})
}

// linkedCase is the case the publication is linked to; opening a sealed case's
// publication is a view of the case (#99).
func linkedCase(r *web.Request, p *models.Publication, cases []legalcase.CaseOption) (*pages.PublicationCase, error) {
	if p.LegalCaseID == nil {
		return nil, nil
	}
	row, err := legalcase.FindVisible(r, *p.LegalCaseID)
	if err != nil {
		return nil, err
	}
	if err := legalcase.RecordView(r, row, models.CurrentUser(r).ID, legalcase.SurfacePublication); err != nil {
		return nil, err
	}
	for _, c := range cases {
		if c.ID == row.ID {
			return &pages.PublicationCase{ID: c.ID, Title: c.Title, CaseNumber: c.CaseNumber}, nil
		}
	}

	return nil, nil
}

func withDetails(r *web.Request, p *models.Publication, cases []legalcase.CaseOption, page pages.PublicationShow) (pages.PublicationShow, error) {
	var err error
	if page.CanManage {
		page.Cases = caseChoices(cases)
	}
	if page.CanCreateDeadline {
		page.Members, err = team.Members(r, p.FirmID)
	}
	if err == nil {
		page.SuggestedUser, err = suggested(r, p)
	}
	if err == nil {
		page.Deadlines, err = linkedDeadlines(r, p)
	}
	if err == nil {
		page.Publication, err = viewOf(r, p)
	}

	return page, err
}

func caseChoices(cases []legalcase.CaseOption) []pages.PublicationCase {
	out := make([]pages.PublicationCase, 0, len(cases))
	for _, c := range cases {
		out = append(out, pages.PublicationCase{ID: c.ID, Title: c.Title, CaseNumber: c.CaseNumber})
	}

	return out
}

func suggested(ctx context.Context, p *models.Publication) (*team.MemberOption, error) {
	if p.SuggestedUserID == nil {
		return nil, nil
	}
	users, err := model.Query[models.User]().WhereEq("id", *p.SuggestedUserID).Get(ctx)
	if err != nil || len(users) == 0 {
		return nil, err
	}

	return &team.MemberOption{ID: users[0].ID, Name: users[0].Name}, nil
}

func linkedDeadlines(ctx context.Context, p *models.Publication) ([]pages.LinkedDeadline, error) {
	links, err := model.Query[models.PublicationDeadline]().WhereEq("firm_id", p.FirmID).WhereEq("publication_id", p.ID).Get(ctx)
	out := []pages.LinkedDeadline{}
	if err != nil || len(links) == 0 {
		return out, err
	}
	ids := make([]int64, 0, len(links))
	for _, l := range links {
		ids = append(ids, l.DeadlineID)
	}
	rows, err := model.Query[models.Deadline]().WhereEq("firm_id", p.FirmID).WhereIn("id", ids).OrderBy("fatal_deadline").Get(ctx)
	for _, d := range rows {
		out = append(out, pages.LinkedDeadline{ID: d.ID, Title: d.Title, FatalDeadline: d.FatalDeadline, Completed: d.CompletedAt != nil, Cancelled: d.CancelledAt != nil})
	}

	return out, err
}

func viewOf(ctx context.Context, p *models.Publication) (pages.PublicationView, error) {
	revisions, err := model.Query[models.PublicationRevision]().WhereEq("firm_id", p.FirmID).WhereEq("publication_id", p.ID).Count(ctx)
	if err != nil {
		return pages.PublicationView{}, err
	}
	content := pubs.ContentOf(p)
	text := pubs.HTMLToText(content.RawText)
	if p.ContentPurgedAt != nil {
		text = purgedText
	}

	return pages.PublicationView{
		ID: p.ID, Source: p.Source, SourceID: p.SourceID, SourceURL: content.SourceURL, Tribunal: p.Tribunal, CourtUnit: p.CourtUnit,
		CaseNumber: content.CaseNumber, CourtRef: courtRefOf(content.CaseNumber), CommunicationType: p.CommunicationType,
		DocumentType: p.DocumentType, ProceduralClass: p.ProceduralClass, Medium: p.Medium, AvailabilityDate: p.AvailabilityDate,
		PublicationDate: p.PublicationDate, PublicationRuleVersion: p.PublicationRuleVersion, Status: p.Status, MatchReason: p.MatchReason,
		DismissedReason: p.DismissedReason, Cancelled: p.IsCancelled(), CancelledOn: p.CancelledOn, CancellationReason: p.CancellationReason,
		FirstSeenAt: p.FirstSeenAt, LastSeenAt: p.LastSeenAt, Revisions: int64(revisions), Text: text, Lawyers: lawyersOf(content.RawPayload),
	}, nil
}

func courtRefOf(number *string) *string {
	if number == nil {
		return nil
	}
	ref, ok := courtref.Parse(*number)
	if !ok {
		return nil
	}
	code, ok := ref.Code()
	if !ok {
		return nil
	}

	return &code
}

// lawyersOf lists the recipient lawyers of the payload with their OAB pair.
func lawyersOf(payload map[string]any) []pages.PublicationLawyer {
	out := []pages.PublicationLawyer{}
	entries, _ := payload["destinatarioadvogados"].([]any)
	for _, entry := range entries {
		item, _ := entry.(map[string]any)
		lawyer, _ := item["advogado"].(map[string]any)
		name, _ := lawyer["nome"].(string)
		number, _ := lawyer["numero_oab"].(string)
		state, _ := lawyer["uf_oab"].(string)
		out = append(out, pages.PublicationLawyer{Name: name, OAB: oabLabel(number, state)})
	}

	return out
}

func oabLabel(number, state string) *string {
	n, s := oab.NormalizeNumber(number), oab.NormalizeSection(state)
	if n == "" || s == "" {
		return nil
	}
	label := "OAB/" + s + " " + n

	return &label
}
