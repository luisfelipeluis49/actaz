package docvalidation

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ToolFinding summarizes a requirement's latest validation result without file bytes.
type ToolFinding struct {
	Outcome           string   `json:"outcome"`
	DetectedKind      string   `json:"detected_kind"`
	KindMatches       *bool    `json:"kind_matches"`
	Legibility        string   `json:"legibility"`
	WithinMaxAge      *bool    `json:"within_max_age"`
	HolderNameMatches string   `json:"holder_name_matches"`
	Completeness      string   `json:"completeness"`
	Confidence        string   `json:"confidence"`
	Issues            []string `json:"issues"`
}

// ToolRequirementItem is one case requirement exposed to the `documentos_exigidos` agent tool.
type ToolRequirementItem struct {
	ID               int64        `json:"id"`
	Label            string       `json:"label"`
	ExpectedKind     string       `json:"expected_kind"`
	Status           string       `json:"status"`
	ManualValidation bool         `json:"manual_validation"`
	VaultDocumentID  *int64       `json:"vault_document_id"`
	LatestFinding    *ToolFinding `json:"latest_finding"`
}

// ToolInspection is the output of InspectCaseRequirements (stand-in for the AGENTS `documentos_exigidos` tool).
type ToolInspection struct {
	Outcome      string                `json:"outcome"`
	Message      string                `json:"message,omitempty"`
	LegalCaseID  int64                 `json:"legal_case_id,omitempty"`
	Requirements []ToolRequirementItem `json:"requirements,omitempty"`
}

// InspectCaseRequirements implements the sealed-safe `documentos_exigidos` read contract.
func InspectCaseRequirements(ctx context.Context, user *models.User, firmID, caseID int64) (ToolInspection, error) {
	memberCtx, err := authorizeInspectMember(ctx, user, firmID)
	if err != nil {
		return ToolInspection{}, err
	}
	c, err := legalcase.FindVisible(memberCtx, caseID)
	if err != nil {
		return ToolInspection{}, httperr.NotFound()
	}
	if c.IsSealed {
		return ToolInspection{Outcome: "sealed_placeholder", Message: SealedPlaceholder}, nil
	}

	return loadOpenCaseRequirements(memberCtx, firmID, c.ID)
}

func authorizeInspectMember(ctx context.Context, user *models.User, firmID int64) (context.Context, error) {
	if user == nil {
		return ctx, httperr.Forbidden()
	}
	memberCtx, err := ensureMemberCtx(ctx, user.ID, firmID)
	if err != nil {
		return ctx, err
	}
	if !tenancy.Can(memberCtx, policies.PermissionValidateDocuments, policies.PermissionCasesView) {
		return ctx, httperr.Forbidden()
	}
	if !tenancy.Can(memberCtx, policies.PermissionCasesView) {
		return ctx, httperr.NotFound()
	}

	return memberCtx, nil
}

func loadOpenCaseRequirements(ctx context.Context, firmID, caseID int64) (ToolInspection, error) {
	reqs, err := model.Query[models.DocumentRequirement]().
		WhereEq("firm_id", firmID).WhereEq("legal_case_id", caseID).OrderBy("id").Limit(50).Get(ctx)
	if err != nil {
		return ToolInspection{}, err
	}
	items, err := mapToolRequirementItems(ctx, firmID, reqs)
	if err != nil {
		return ToolInspection{}, err
	}

	return ToolInspection{Outcome: "ok", LegalCaseID: caseID, Requirements: items}, nil
}

func mapToolRequirementItems(ctx context.Context, firmID int64, reqs []models.DocumentRequirement) ([]ToolRequirementItem, error) {
	items := make([]ToolRequirementItem, 0, len(reqs))
	for _, r := range reqs {
		finding, err := latestToolFinding(ctx, firmID, r.ID)
		if err != nil {
			return nil, err
		}
		items = append(items, ToolRequirementItem{
			ID: r.ID, Label: r.LabelEncrypted.Value, ExpectedKind: r.ExpectedKind,
			Status: r.Status, ManualValidation: r.ManualValidation,
			VaultDocumentID: r.VaultDocumentID, LatestFinding: finding,
		})
	}

	return items, nil
}

func latestToolFinding(ctx context.Context, firmID, reqID int64) (*ToolFinding, error) {
	res, err := model.Query[models.DocumentValidationResult]().
		WhereEq("firm_id", firmID).WhereEq("requirement_id", reqID).OrderByDesc("id").First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}

	return mapToolFinding(res), nil
}

func mapToolFinding(res models.DocumentValidationResult) *ToolFinding {
	var issues []string
	_ = json.Unmarshal([]byte(res.IssuesJSONEncrypted.Value), &issues)
	if issues == nil {
		issues = []string{}
	}

	return &ToolFinding{
		Outcome: res.Outcome, DetectedKind: res.DetectedKind, KindMatches: res.KindMatches,
		Legibility: res.Legibility, WithinMaxAge: res.WithinMaxAge, HolderNameMatches: res.HolderNameMatches,
		Completeness: res.Completeness, Confidence: res.Confidence, Issues: issues,
	}
}
