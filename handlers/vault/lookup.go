// Package vault serves the encrypted Document Vault (Jurídico > Documentos / Cofre).
package vault

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	svc "github.com/luisfelipeluis49/actaz/support/vault"
)

const indexPath = "/erp/juridico/documentos"

func findDocument(ctx context.Context, firmID, id int64) (models.VaultDocument, error) {
	doc, err := model.Query[models.VaultDocument]().
		WhereEq("firm_id", firmID).WhereEq("id", id).WhereNull("deleted_at").First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.VaultDocument{}, httperr.NotFound()
	}

	return doc, err
}

func visibleCaseForDocument(r *web.Request, doc *models.VaultDocument) (*models.LegalCase, error) {
	if doc.LegalCaseID == nil {
		return nil, nil
	}
	if !tenancy.Can(r, policies.PermissionCasesView) {
		return nil, httperr.NotFound()
	}

	return legalcase.FindVisible(r, *doc.LegalCaseID)
}

func documentRowIsVisible(caseID *int64, visibleCase *models.LegalCase) bool {
	return caseID == nil || visibleCase != nil
}

func visibleDocumentOrNotFound(r *web.Request, firmID, id int64) (models.VaultDocument, *models.LegalCase, error) {
	doc, err := findDocument(r, firmID, id)
	if err != nil {
		return models.VaultDocument{}, nil, err
	}
	c, err := visibleCaseForDocument(r, &doc)
	if err != nil {
		return models.VaultDocument{}, nil, httperr.NotFound()
	}
	visible, err := svc.IsVisibleTo(r, &doc)
	if err != nil {
		return models.VaultDocument{}, nil, err
	}
	if !visible {
		return models.VaultDocument{}, nil, httperr.NotFound()
	}

	return doc, c, nil
}

func firmMemberNames(ctx context.Context, firmID int64) (map[int64]string, error) {
	members, err := team.Members(ctx, firmID)
	if err != nil {
		return nil, err
	}
	names := make(map[int64]string, len(members))
	for _, m := range members {
		names[m.ID] = m.Name
	}

	return names, nil
}
