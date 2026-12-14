package vault

import (
	"slices"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/crypt"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	svc "github.com/luisfelipeluis49/actaz/support/vault"
)

const (
	vaultListLimit = 100
	logListLimit   = 50
)

type filterQuery struct {
	LifecycleState string `json:"lifecycle_state"`
}

// Index renders the firm's Vault documents page with sealed-case and confidentiality filtering.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewVaultDocuments()); err != nil {
		return web.Fail(err)
	}
	page, err := buildIndex(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildIndex(r *web.Request) (pages.Vault, error) {
	selected := selectedLifecycleFilter(r)
	docs, err := queryVisibleDocs(r, selected)
	if err != nil {
		return pages.Vault{}, err
	}
	rows, err := buildRowsAndAudit(r, docs)
	if err != nil {
		return pages.Vault{}, err
	}

	return assemblePage(r, rows, selected)
}

func assemblePage(r *web.Request, rows []pages.VaultDocumentRow, selected *string) (pages.Vault, error) {
	caseOptions, err := visibleCaseOptions(r)
	if err != nil {
		return pages.Vault{}, err
	}
	contactOptions, err := visibleContactOptions(r)
	if err != nil {
		return pages.Vault{}, err
	}

	return pages.Vault{
		Firm: *tenancy.CurrentFirm(r), Documents: rows, Cases: caseOptions, Contacts: contactOptions,
		Kinds: append([]string{}, models.DocumentKinds...), LifecycleStates: append([]string{}, models.LifecycleStates...),
		SelectedLifecycleState: selected, CanManage: tenancy.Can(r, policies.PermissionVaultManage),
		CanManageLifecycle: tenancy.Can(r, policies.PermissionVaultLifecycle), CanDispose: tenancy.Can(r, policies.PermissionVaultDispose),
	}, nil
}

func selectedLifecycleFilter(r *web.Request) *string {
	var q filterQuery
	_ = r.QueryInto(&q)
	trimmed := strings.TrimSpace(q.LifecycleState)
	if slices.Contains(models.LifecycleStates, trimmed) {
		return &trimmed
	}

	return nil
}

func queryVisibleDocs(r *web.Request, state *string) ([]models.VaultDocument, error) {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return nil, err
	}
	q := model.Query[models.VaultDocument]().WhereEq("firm_id", viewer.FirmID).WhereNull("deleted_at")
	if viewer.CanViewCases {
		sql, args := viewer.VisibleCaseIDs(r)
		q = q.WhereRaw("(legal_case_id IS NULL OR legal_case_id IN ("+sql+"))", args...)
	} else {
		q = q.WhereNull("legal_case_id")
	}
	if state != nil {
		q = q.WhereEq("lifecycle_state", *state)
	}

	return q.OrderByDesc("id").Limit(vaultListLimit).Get(r)
}

type indexContext struct {
	firmID          int64
	userID          int64
	names           map[int64]string
	canManageLife   bool
	canViewContacts bool
	firmRequireRev  bool
	disclosedDocs   []int64
	disclosedSealed map[int64]*models.LegalCase
}

func buildRowsAndAudit(r *web.Request, docs []models.VaultDocument) ([]pages.VaultDocumentRow, error) {
	ic, err := newIndexContext(r)
	if err != nil {
		return nil, err
	}
	rows := make([]pages.VaultDocumentRow, 0, len(docs))
	for i := range docs {
		row, ok, err := buildDocumentRow(r, &ic, &docs[i])
		if err != nil {
			return nil, err
		}
		if ok {
			rows = append(rows, row)
		}
	}

	return rows, recordDisclosures(r, &ic)
}

func newIndexContext(r *web.Request) (indexContext, error) {
	firmID := tenancy.FirmID(r)
	names, err := firmMemberNames(r, firmID)
	if err != nil {
		return indexContext{}, err
	}
	_, requireRev, err := svc.SecurityDefaults(r, firmID)
	if err != nil {
		return indexContext{}, err
	}

	return indexContext{
		firmID: firmID, userID: models.CurrentUser(r).ID, names: names,
		canManageLife: tenancy.Can(r, policies.PermissionVaultLifecycle), canViewContacts: tenancy.Can(r, policies.PermissionViewContacts),
		firmRequireRev: requireRev, disclosedSealed: map[int64]*models.LegalCase{},
	}, nil
}

func buildDocumentRow(r *web.Request, ic *indexContext, doc *models.VaultDocument) (pages.VaultDocumentRow, bool, error) {
	c, _ := visibleCaseForDocument(r, doc)
	if !documentRowIsVisible(doc.LegalCaseID, c) {
		return pages.VaultDocumentRow{}, false, nil
	}
	visible, err := svc.IsVisibleTo(r, doc)
	if err != nil || !visible {
		return pages.VaultDocumentRow{}, false, err
	}
	row, err := hydrateDocumentRow(r, ic, doc, c)
	if err != nil {
		return pages.VaultDocumentRow{}, false, err
	}
	ic.disclosedDocs = append(ic.disclosedDocs, doc.ID)
	if c != nil && c.IsSealed {
		ic.disclosedSealed[c.ID] = c
	}

	return row, true, nil
}

func hydrateDocumentRow(r *web.Request, ic *indexContext, doc *models.VaultDocument, c *models.LegalCase) (pages.VaultDocumentRow, error) {
	title, err := svc.Title(r, doc)
	if err != nil {
		return pages.VaultDocumentRow{}, err
	}
	versions, err := loadVersionRows(r, ic, doc.ID)
	if err != nil {
		return pages.VaultDocumentRow{}, err
	}
	logs, err := loadLifecycleLogRows(r, ic, doc.ID)
	if err != nil {
		return pages.VaultDocumentRow{}, err
	}
	contactID, contactName, err := resolveContactLabel(r, ic, doc.ContactID)
	if err != nil {
		return pages.VaultDocumentRow{}, err
	}

	return assembleDocRow(ic, doc, title, c, contactID, contactName, versions, logs), nil
}

func assembleDocRow(ic *indexContext, doc *models.VaultDocument, title string, c *models.LegalCase, contactID *int64, contactName *string, versions []pages.VaultVersionRow, logs []pages.VaultLifecycleLogRow) pages.VaultDocumentRow {
	effRev := doc.RequiresReview || ic.firmRequireRev
	kind, size, mime, sum, created := doc.Kind, doc.SizeBytes, doc.MimeType, doc.Sha256, doc.CreatedAt

	return pages.VaultDocumentRow{
		ID: doc.ID, Title: title, Kind: &kind, ConfidentialityLevel: doc.ConfidentialityLevel,
		LifecycleState: doc.LifecycleState, RequiresReview: effRev, CurrentVersionNumber: doc.CurrentVersionNumber,
		Revision: doc.Revision, AllowedTransitions: rowTransitions(ic, doc.LifecycleState, effRev),
		DocumentOrigin: doc.DocumentOrigin, DigitizedAt: doc.DigitizedAt, DigitizedByName: encryptedText(doc.DigitizedByNameEncrypted),
		DigitizationDocumentType: doc.DigitizationDocumentType, DigitizationProcess: encryptedText(doc.DigitizationProcessEncrypted),
		LastIntegrityCheckAt: doc.LastIntegrityCheckAt, LastIntegrityStatus: doc.LastIntegrityStatus,
		RetentionEndsOn: doc.RetentionEndsOn, LegalHold: doc.LegalHold, LegalHoldReason: encryptedText(doc.LegalHoldReasonEncrypted),
		CaseID: doc.LegalCaseID, CaseLabel: caseLabelOf(c), ContactID: contactID, ContactName: contactName,
		UploadedBy: lookupName(ic.names, doc.UploadedByID), SizeBytes: &size, MimeType: &mime, Sha256: &sum,
		CreatedAt: &created, CanDelete: doc.CanDelete(), Versions: versions, LifecycleLogs: logs,
	}
}

func rowTransitions(ic *indexContext, state string, requiresReview bool) []string {
	if !ic.canManageLife {
		return []string{}
	}

	return svc.AllowedNextStates(state, requiresReview)
}

func loadVersionRows(r *web.Request, ic *indexContext, docID int64) ([]pages.VaultVersionRow, error) {
	raw, err := model.Query[models.VaultDocumentVersion]().
		WhereEq("firm_id", ic.firmID).WhereEq("document_id", docID).WhereNull("erased_at").
		OrderByDesc("version_number").Get(r)
	if err != nil {
		return nil, err
	}
	rows := make([]pages.VaultVersionRow, 0, len(raw))
	for _, v := range raw {
		rows = append(rows, pages.VaultVersionRow{
			ID: v.ID, VersionNumber: v.VersionNumber, MimeType: v.MimeType, SizeBytes: v.SizeBytes,
			Sha256: v.Sha256, UploadedBy: lookupName(ic.names, v.UploadedByID),
			ChangeNote: encryptedText(v.ChangeNoteEncrypted), RestoredFromVersionID: v.RestoredFromVersionID, CreatedAt: v.CreatedAt,
		})
	}

	return rows, nil
}

func loadLifecycleLogRows(r *web.Request, ic *indexContext, docID int64) ([]pages.VaultLifecycleLogRow, error) {
	raw, err := model.Query[models.VaultDocumentLifecycleLog]().
		WhereEq("firm_id", ic.firmID).WhereEq("document_id", docID).OrderByDesc("id").Limit(logListLimit).Get(r)
	if err != nil {
		return nil, err
	}
	rows := make([]pages.VaultLifecycleLogRow, 0, len(raw))
	for _, l := range raw {
		rows = append(rows, pages.VaultLifecycleLogRow{
			ID: l.ID, FromState: l.FromState, ToState: l.ToState, Actor: actorName(ic.names, l.UserID, l.UserPseudonym),
			Reason: encryptedText(l.ReasonEncrypted), OutsidePlatformSigned: l.OutsidePlatformSigned, CreatedAt: l.CreatedAt,
		})
	}

	return rows, nil
}

func resolveContactLabel(r *web.Request, ic *indexContext, contactID *int64) (*int64, *string, error) {
	if contactID == nil {
		return nil, nil, nil
	}
	if !ic.canViewContacts {
		restricted := "Contato restrito"
		return nil, &restricted, nil
	}
	rows, err := model.Query[models.Contact]().WhereEq("firm_id", ic.firmID).WhereEq("id", *contactID).Limit(1).Get(r)
	if err != nil || len(rows) == 0 {
		return nil, nil, err
	}

	return contactID, &rows[0].Name, nil
}

func visibleCaseOptions(r *web.Request) ([]pages.VaultCaseOption, error) {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil || !viewer.CanViewCases {
		return []pages.VaultCaseOption{}, err
	}
	options, err := viewer.VisibleCases(r)
	if err != nil {
		return nil, err
	}

	return mapCaseOptions(options), nil
}

func mapCaseOptions(options []legalcase.CaseOption) []pages.VaultCaseOption {
	n := min(len(options), vaultListLimit)
	out := make([]pages.VaultCaseOption, 0, n)
	for _, opt := range options[:n] {
		label := opt.Title
		if opt.CaseNumber != nil {
			label = *opt.CaseNumber
		}
		out = append(out, pages.VaultCaseOption{ID: opt.ID, Label: label})
	}

	return out
}

func visibleContactOptions(r *web.Request) ([]pages.VaultContactOption, error) {
	if !tenancy.Can(r, policies.PermissionViewContacts) {
		return []pages.VaultContactOption{}, nil
	}
	contacts, err := model.Query[models.Contact]().WhereEq("firm_id", tenancy.FirmID(r)).OrderBy("name").Limit(vaultListLimit).Get(r)
	if err != nil {
		return nil, err
	}
	out := make([]pages.VaultContactOption, 0, len(contacts))
	for _, c := range contacts {
		out = append(out, pages.VaultContactOption{ID: c.ID, Name: c.Name})
	}

	return out, nil
}

func recordDisclosures(r *web.Request, ic *indexContext) error {
	for _, docID := range ic.disclosedDocs {
		if err := svc.RecordAccess(r, ic.firmID, docID, ic.userID, "view"); err != nil {
			return err
		}
	}
	for _, c := range ic.disclosedSealed {
		if err := legalcase.RecordView(r, c, ic.userID, models.SurfaceVault); err != nil {
			return err
		}
	}

	return nil
}

func caseLabelOf(c *models.LegalCase) *string {
	if c == nil {
		return nil
	}
	text := legalcase.TextOf(c)
	if text.CaseNumber != nil {
		return text.CaseNumber
	}

	return &text.Title
}

func encryptedText(val *crypt.Encrypted[string]) *string {
	if val == nil {
		return nil
	}
	s := val.Value

	return &s
}

func lookupName(names map[int64]string, id *int64) *string {
	if id == nil {
		return nil
	}
	name, ok := names[*id]
	if !ok {
		return nil
	}

	return &name
}

func actorName(names map[int64]string, id *int64, pseudonym *string) *string {
	if id != nil {
		return lookupName(names, id)
	}

	return pseudonym
}
