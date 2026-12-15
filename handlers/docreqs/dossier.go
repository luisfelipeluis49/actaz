package docreqs

import (
	"context"
	"encoding/json"
	"fmt"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// ExpectedKindOptions returns the selectable document kind options for the dossier form.
func ExpectedKindOptions() []pages.ExpectedKindOption {
	out := make([]pages.ExpectedKindOption, 0, len(models.ExpectedKinds))
	for _, kind := range models.ExpectedKinds {
		out = append(out, pages.ExpectedKindOption{Value: kind, Label: models.ExpectedKindLabelPT(kind)})
	}

	return out
}

// DossierSection loads requirements, contact options, and attachable Vault documents for a case dossier.
func DossierSection(r *web.Request, c *models.LegalCase) ([]pages.DocumentRequirementView, []pages.CaseContactOption, []pages.CaseVaultOption, error) {
	reqs, err := model.Query[models.DocumentRequirement]().
		WhereEq("firm_id", c.FirmID).WhereEq("legal_case_id", c.ID).OrderBy("id").Get(r)
	if err != nil {
		return nil, nil, nil, err
	}
	views, err := buildRequirementViews(r, c.FirmID, reqs)
	if err != nil {
		return nil, nil, nil, err
	}
	contacts, err := loadCaseContacts(r, c)
	if err != nil {
		return nil, nil, nil, err
	}
	vaultDocs, err := loadCaseVaultDocs(r, c)

	return views, contacts, vaultDocs, err
}

func buildRequirementViews(r *web.Request, firmID int64, reqs []models.DocumentRequirement) ([]pages.DocumentRequirementView, error) {
	resultsByReq, err := loadResultsByRequirement(r, firmID, reqs)
	if err != nil {
		return nil, err
	}
	contactNames, err := loadContactNames(r, firmID, reqs)
	if err != nil {
		return nil, err
	}
	reviewerNames, err := loadReviewerNames(r, firmID)
	if err != nil {
		return nil, err
	}
	docTitles, err := loadVisibleDocTitles(r, firmID, reqs)
	if err != nil {
		return nil, err
	}

	return mapRequirementViews(reqs, resultsByReq, contactNames, reviewerNames, docTitles), nil
}

func loadResultsByRequirement(ctx context.Context, firmID int64, reqs []models.DocumentRequirement) (map[int64][]pages.ValidationResultView, error) {
	out := map[int64][]pages.ValidationResultView{}
	if len(reqs) == 0 {
		return out, nil
	}
	ids := make([]int64, 0, len(reqs))
	for _, r := range reqs {
		ids = append(ids, r.ID)
	}
	rows, err := model.Query[models.DocumentValidationResult]().
		WhereEq("firm_id", firmID).WhereIn("requirement_id", ids).OrderByDesc("id").Get(ctx)
	if err != nil {
		return nil, err
	}
	for _, row := range rows {
		out[row.RequirementID] = append(out[row.RequirementID], mapValidationResult(row))
	}

	return out, nil
}

func mapValidationResult(row models.DocumentValidationResult) pages.ValidationResultView {
	var issues []string
	_ = json.Unmarshal([]byte(row.IssuesJSONEncrypted.Value), &issues)
	if issues == nil {
		issues = []string{}
	}

	return pages.ValidationResultView{
		ID: row.ID, VaultDocumentID: row.VaultDocumentID, Outcome: row.Outcome,
		DetectedKind: row.DetectedKind, DetectedKindLabel: models.ExpectedKindLabelPT(row.DetectedKind),
		KindMatches: row.KindMatches, Legibility: row.Legibility,
		DetectedIssueDate: formatDatePtr(row.DetectedIssueDate), DetectedExpiryDate: formatDatePtr(row.DetectedExpiryDate),
		AgeDays: row.AgeDays, WithinMaxAge: row.WithinMaxAge, HolderNameMatches: row.HolderNameMatches,
		Completeness: row.Completeness, Confidence: row.Confidence, Issues: issues,
		Summary: decryptedOpt(row.SummaryEncrypted), Provider: row.Provider, Model: row.Model,
		RequestID: row.RequestID, CreatedAt: row.CreatedAt,
	}
}

func loadContactNames(ctx context.Context, firmID int64, reqs []models.DocumentRequirement) (map[int64]string, error) {
	out := map[int64]string{}
	if len(reqs) == 0 {
		return out, nil
	}
	ids := make([]int64, 0, len(reqs))
	for _, req := range reqs {
		ids = append(ids, req.ContactID)
	}
	contacts, err := model.Query[models.Contact]().WhereEq("firm_id", firmID).WhereIn("id", ids).Get(ctx)
	for _, c := range contacts {
		out[c.ID] = c.Name
	}

	return out, err
}

func loadReviewerNames(ctx context.Context, firmID int64) (map[int64]string, error) {
	members, err := team.Members(ctx, firmID)
	out := make(map[int64]string, len(members))
	for _, m := range members {
		out[m.ID] = m.Name
	}

	return out, err
}

func loadVisibleDocTitles(ctx context.Context, firmID int64, reqs []models.DocumentRequirement) (map[int64]string, error) {
	out := map[int64]string{}
	ids := linkedDocIDs(reqs)
	if len(ids) == 0 {
		return out, nil
	}
	docs, err := model.Query[models.VaultDocument]().WhereEq("firm_id", firmID).WhereIn("id", ids).Get(ctx)
	if err != nil {
		return nil, err
	}

	return visibleTitleMap(ctx, docs)
}

func linkedDocIDs(reqs []models.DocumentRequirement) []int64 {
	var ids []int64
	for _, r := range reqs {
		if r.VaultDocumentID != nil {
			ids = append(ids, *r.VaultDocumentID)
		}
	}

	return ids
}

func visibleTitleMap(ctx context.Context, docs []models.VaultDocument) (map[int64]string, error) {
	out := make(map[int64]string, len(docs))
	for i := range docs {
		d := &docs[i]
		if d.DeletedAt != nil || d.ErasedAt != nil {
			continue
		}
		visible, err := vault.IsVisibleTo(ctx, d)
		if err != nil || !visible {
			continue
		}
		title, err := vault.Title(ctx, d)
		if err != nil {
			title = fmt.Sprintf("Documento #%d", d.ID)
		}
		out[d.ID] = title
	}

	return out, nil
}

func mapRequirementViews(reqs []models.DocumentRequirement, resultsByReq map[int64][]pages.ValidationResultView, contactNames, reviewerNames, docTitles map[int64]string) []pages.DocumentRequirementView {
	views := make([]pages.DocumentRequirementView, 0, len(reqs))
	for _, req := range reqs {
		history := resultsByReq[req.ID]
		if history == nil {
			history = []pages.ValidationResultView{}
		}
		var latest *pages.ValidationResultView
		if len(history) > 0 {
			first := history[0]
			latest = &first
			history = history[1:]
		}
		views = append(views, assembleRequirementView(req, latest, history, contactNames, reviewerNames, docTitles))
	}

	return views
}

func assembleRequirementView(req models.DocumentRequirement, latest *pages.ValidationResultView, history []pages.ValidationResultView, contactNames, reviewerNames, docTitles map[int64]string) pages.DocumentRequirementView {
	return pages.DocumentRequirementView{
		ID: req.ID, Label: req.LabelEncrypted.Value, ExpectedKind: req.ExpectedKind,
		ExpectedKindLabel: models.ExpectedKindLabelPT(req.ExpectedKind), MaxAgeDays: req.MaxAgeDays,
		Status: req.Status, ManualValidation: req.ManualValidation, ContactID: req.ContactID,
		ContactName: lookupMapName(contactNames, &req.ContactID), VaultDocumentID: req.VaultDocumentID,
		VaultDocumentTitle: lookupMapName(docTitles, req.VaultDocumentID),
		ReviewedByName:     lookupMapName(reviewerNames, req.ReviewedByID), ReviewedAt: req.ReviewedAt,
		ReviewNotes: decryptedOpt(req.ReviewNotesEncrypted), LatestResult: latest, History: history,
		PortalRequested: req.PortalRequested, PortalInstruction: decryptedOpt(req.PortalInstructionEncrypted),
		PortalDueOn: formatDatePtr(req.PortalDueOn), PortalClientMessage: decryptedOpt(req.PortalClientMessageEncrypted),
	}
}

func loadCaseContacts(r *web.Request, c *models.LegalCase) ([]pages.CaseContactOption, error) {
	q := model.Query[models.Contact]().WhereEq("firm_id", c.FirmID)
	if !tenancy.Can(r, policies.PermissionViewContacts) {
		if c.ContactID == nil {
			return []pages.CaseContactOption{}, nil
		}
		q = q.WhereEq("id", *c.ContactID)
	}
	contacts, err := q.OrderBy("name").Limit(100).Get(r)
	if err != nil {
		return nil, err
	}
	out := make([]pages.CaseContactOption, 0, len(contacts))
	for _, item := range contacts {
		out = append(out, pages.CaseContactOption{ID: item.ID, Name: item.Name})
	}

	return out, nil
}

func loadCaseVaultDocs(r *web.Request, c *models.LegalCase) ([]pages.CaseVaultOption, error) {
	if !tenancy.Can(r, policies.PermissionVaultView) {
		return []pages.CaseVaultOption{}, nil
	}
	docs, err := model.Query[models.VaultDocument]().
		WhereEq("firm_id", c.FirmID).WhereNull("deleted_at").WhereNull("erased_at").
		WhereRaw("(legal_case_id = ? OR legal_case_id IS NULL)", c.ID).OrderByDesc("id").Limit(100).Get(r)
	if err != nil {
		return nil, err
	}

	return filterVisibleVaultOptions(r, docs)
}

func filterVisibleVaultOptions(ctx context.Context, docs []models.VaultDocument) ([]pages.CaseVaultOption, error) {
	out := make([]pages.CaseVaultOption, 0, len(docs))
	for i := range docs {
		d := &docs[i]
		visible, err := vault.IsVisibleTo(ctx, d)
		if err != nil || !visible {
			continue
		}
		title, err := vault.Title(ctx, d)
		if err != nil {
			title = fmt.Sprintf("Documento #%d", d.ID)
		}
		out = append(out, pages.CaseVaultOption{ID: d.ID, Title: title, MimeType: d.MimeType})
	}

	return out, nil
}

func formatDatePtr(d *date.Date) *string {
	if d == nil {
		return nil
	}
	s := d.String()

	return &s
}

func decryptedOpt(v *crypt.Encrypted[string]) *string {
	if v == nil {
		return nil
	}
	s := v.Value

	return &s
}

func lookupMapName(m map[int64]string, id *int64) *string {
	if id == nil {
		return nil
	}
	val, ok := m[*id]
	if !ok {
		return nil
	}

	return &val
}
