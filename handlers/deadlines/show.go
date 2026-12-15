package deadlines

import (
	"context"
	"fmt"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/agenda"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// Show renders Erp/Law/Deadlines/Show with the work workflow, filing proofs, and abilities.
func Show(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewDeadlines()); err != nil {
		return web.Fail(err)
	}
	d, c, err := loadAndRecordDeadline(r)
	if err != nil {
		return web.Fail(err)
	}
	page, err := buildShowPage(r, &d, &c)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func loadAndRecordDeadline(r *web.Request) (models.Deadline, models.LegalCase, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.Deadline{}, models.LegalCase{}, httperr.NotFound()
	}
	d, c, err := deadlinecalc.FindVisible(r, id)
	if err != nil {
		return d, c, err
	}

	return d, c, legalcase.RecordView(r, &c, models.CurrentUser(r).ID, legalcase.SurfaceDeadline)
}

func buildShowPage(r *web.Request, d *models.Deadline, c *models.LegalCase) (pages.DeadlineShow, error) {
	firmID := tenancy.FirmID(r)
	members, err := team.Members(r, firmID)
	if err != nil {
		return pages.DeadlineShow{}, err
	}
	proofs, isFiler, err := buildProofRows(r, d, c, members)
	if err != nil {
		return pages.DeadlineShow{}, err
	}
	abilities := showAbilities(r, d, isFiler)
	assignable, err := assignableFor(r, abilities.Assign, members, firmID, c.ID)
	if err != nil {
		return pages.DeadlineShow{}, err
	}

	return assembleShowPage(r, d, c, members, proofs, assignable, abilities), nil
}

func assembleShowPage(r *web.Request, d *models.Deadline, c *models.LegalCase, members []team.MemberOption, proofs []pages.ProofRow, assignable []team.MemberOption, abilities pages.DeadlineAbilities) pages.DeadlineShow {
	return pages.DeadlineShow{
		Firm: *tenancy.CurrentFirm(r), Deadline: buildDetail(d, c, members),
		Proofs: proofs, Assignable: assignable, Abilities: abilities,
		Today: agenda.Today(r), Warning: flashWarning(r), MaxProofKilobytes: models.ProofMaxKilobytes,
	}
}

func buildDetail(d *models.Deadline, c *models.LegalCase, members []team.MemberOption) pages.DeadlineDetail {
	text := legalcase.TextOf(c)
	return pages.DeadlineDetail{
		ID: d.ID, Title: d.Title, Kind: d.Kind, SubstantiveNature: detailNature(d),
		LegalCaseID: d.LegalCaseID, CaseTitle: text.Title, CaseNumber: text.CaseNumber,
		AssigneeID: d.AssigneeID, AssigneeName: memberNameOf(d.AssigneeID, members),
		SoftDeadline: d.SoftDeadline, FatalDeadline: d.FatalDeadline,
		WorkflowStatus: d.Workflow(), CancelledOn: cancelledOnDate(d), Calculation: detailCalc(d),
	}
}

func detailNature(d *models.Deadline) *deadlines.Nature {
	if d.Kind != "substantive" {
		return nil
	}
	if d.SubstantiveNature != nil {
		return d.SubstantiveNature
	}
	def := deadlines.Judicial

	return &def
}

func detailCalc(d *models.Deadline) *deadlines.Calculation {
	if d.Calculation == nil {
		return nil
	}

	return &d.Calculation.V
}

func cancelledOnDate(d *models.Deadline) *date.Date {
	if d.CancelledAt == nil {
		return nil
	}
	day := date.Of(d.CancelledAt.In(zone.Location))

	return &day
}

func buildProofRows(r *web.Request, d *models.Deadline, c *models.LegalCase, members []team.MemberOption) ([]pages.ProofRow, bool, error) {
	proofs, err := vault.AllProofsFor(r, d.FirmID, d.ID)
	if err != nil {
		return nil, false, err
	}
	tz, err := deadlinecalc.CourtTimeZone(r, d, c)
	if err != nil {
		return nil, false, err
	}
	userID := models.CurrentUser(r).ID
	isFiler := len(proofs) > 0 && proofs[0].ReviewStatus == nil && proofs[0].UploadedByID != nil && *proofs[0].UploadedByID == userID
	rows, err := mapProofRows(r, d, proofs, tz, userID, members)

	return rows, isFiler, err
}

func mapProofRows(ctx context.Context, d *models.Deadline, proofs []models.FilingProof, tz string, userID int64, members []team.MemberOption) ([]pages.ProofRow, error) {
	rows := make([]pages.ProofRow, 0, len(proofs))
	for i := range proofs {
		row, err := proofRowFor(ctx, d, &proofs[i], tz, userID, members)
		if err != nil {
			return nil, err
		}
		rows = append(rows, row)
	}

	return rows, nil
}

func proofRowFor(ctx context.Context, d *models.Deadline, p *models.FilingProof, tz string, userID int64, members []team.MemberOption) (pages.ProofRow, error) {
	if err := recordProofView(ctx, p, userID); err != nil {
		return pages.ProofRow{}, err
	}
	proto, err := vault.ProofProtocolNumber(ctx, p)
	if err != nil {
		return pages.ProofRow{}, err
	}
	reason, err := vault.ProofReturnReason(ctx, p)
	if err != nil {
		return pages.ProofRow{}, err
	}
	after, err := models.FiledAfter(p.FiledAt, d.FatalDeadline, tz)

	return assembleProofRow(d, p, proto, reason, after, members), err
}

func assembleProofRow(d *models.Deadline, p *models.FilingProof, proto string, reason *string, after bool, members []team.MemberOption) pages.ProofRow {
	return pages.ProofRow{
		ID: p.ID, ProtocolNumber: proto, FiledAt: p.FiledAt, UploadedByID: p.UploadedByID,
		Size: p.Size, Mime: p.Mime, Sha256: p.Sha256, ReviewStatus: p.ReviewStatus,
		ReviewedByID: p.ReviewedByID, ReviewedAt: p.ReviewedAt, ReturnReason: reason, CreatedAt: p.CreatedAt,
		UploadedByName: memberNameOf(p.UploadedByID, members), ReviewedByName: memberNameOf(p.ReviewedByID, members),
		DownloadURL: fmt.Sprintf("/erp/juridico/prazos/%d/comprovantes/%d", d.ID, p.ID), AfterFatalDeadline: after,
	}
}

func recordProofView(ctx context.Context, p *models.FilingProof, userID int64) error {
	doc, err := vault.ByFilingProof(ctx, p.FirmID, p.ID)
	if err != nil || doc == nil {
		return err
	}

	return vault.RecordAccess(ctx, doc.FirmID, doc.ID, userID, "view")
}

func showAbilities(r *web.Request, d *models.Deadline, isFiler bool) pages.DeadlineAbilities {
	open := d.CancelledAt == nil
	canWork := open && auth.Authorize(r, policies.WorkDeadline()) == nil
	canCheck := open && auth.Authorize(r, policies.DoubleCheckDeadline()) == nil
	status := d.Workflow()
	userID := models.CurrentUser(r).ID

	return pages.DeadlineAbilities{
		Assign:  canWork && canTransition(status, models.ActionAssign),
		Start:   canWork && canTransition(status, models.ActionStart) && d.AssigneeID != nil && *d.AssigneeID == userID,
		File:    canWork && canTransition(status, models.ActionFile),
		Check:   canCheck && canTransition(status, models.ActionApprove) && !isFiler,
		IsFiler: isFiler,
	}
}

func canTransition(s models.WorkflowStatus, a models.WorkflowAction) bool {
	_, ok := s.After(a)

	return ok
}

func assignableFor(ctx context.Context, canAssign bool, members []team.MemberOption, firmID, caseID int64) ([]team.MemberOption, error) {
	if !canAssign {
		return []team.MemberOption{}, nil
	}
	eligible := make([]team.MemberOption, 0, len(members))
	for _, m := range members {
		ok, err := memberCanWorkCase(ctx, m.ID, firmID, caseID)
		if err != nil {
			return nil, err
		}
		if ok {
			eligible = append(eligible, m)
		}
	}

	return eligible, nil
}

func memberCanWorkCase(ctx context.Context, userID, firmID, caseID int64) (bool, error) {
	member, err := tenancy.Resolve(ctx, userID, firmID)
	if err != nil || member == nil || !member.Can(policies.PermissionCasesManage) {
		return false, err
	}

	return legalcase.CanViewID(ctx, userID, firmID, &caseID)
}

func memberNameOf(id *int64, members []team.MemberOption) *string {
	if id == nil {
		return nil
	}
	for _, m := range members {
		if m.ID == *id {
			name := m.Name
			return &name
		}
	}

	return nil
}

func flashWarning(r *web.Request) *string {
	val, ok := r.Session().Get("warning").(string)
	if !ok || val == "" {
		return nil
	}

	return &val
}
