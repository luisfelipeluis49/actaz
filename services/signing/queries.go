package signing

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// ViewsFor loads signature requests visible to the current user in firmID.
func ViewsFor(ctx context.Context, firmID int64, canManage bool, limit int) ([]RequestView, error) {
	requests, err := model.Query[models.SignatureRequest]().
		WhereEq("firm_id", firmID).OrderByDesc("id").Limit(limit).Get(ctx)
	if err != nil {
		return nil, err
	}
	out := make([]RequestView, 0, len(requests))
	for _, req := range requests {
		view, visible, err := buildRequestView(ctx, firmID, req, canManage)
		if err != nil {
			return nil, err
		}
		if visible {
			out = append(out, view)
		}
	}

	return out, nil
}

func buildRequestView(ctx context.Context, firmID int64, req models.SignatureRequest, canManage bool) (RequestView, bool, error) {
	title, visible, err := visibleDocumentTitle(ctx, firmID, req.VaultDocumentID)
	if err != nil || !visible {
		return RequestView{}, false, err
	}
	signers := []SignerView{}
	if canManage {
		signers, err = SignerViews(ctx, firmID, req.ID)
		if err != nil {
			return RequestView{}, false, err
		}
	}

	return RequestView{Request: req, DocumentTitle: title, Signers: signers}, true, nil
}

func visibleDocumentTitle(ctx context.Context, firmID int64, docID *int64) (*string, bool, error) {
	if docID == nil {
		return nil, true, nil
	}
	doc, err := model.Query[models.VaultDocument]().WhereEq("firm_id", firmID).WhereEq("id", *docID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, true, nil
	}
	if err != nil {
		return nil, false, err
	}
	visible, err := vault.IsVisibleTo(ctx, &doc)
	if err != nil || !visible {
		return nil, false, err
	}
	title, err := vault.Title(ctx, &doc)
	return &title, err == nil, err
}

type signerViewRow struct {
	Position       int32
	NameEncrypted  string
	EmailEncrypted string
	Status         string
	SignedAt       *string
}

// SignerViews returns decrypted signer rows for a signature request.
func SignerViews(ctx context.Context, firmID, requestID int64) ([]SignerView, error) {
	rows, err := db.Select[signerViewRow](ctx, `SELECT position, name_encrypted, email_encrypted, status,
		to_char(signed_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS signed_at
		FROM signature_signers WHERE firm_id = ? AND request_id = ? ORDER BY position`, firmID, requestID)
	if err != nil {
		return nil, err
	}

	return decryptSignerViews(ctx, rows)
}

func decryptSignerViews(ctx context.Context, rows []signerViewRow) ([]SignerView, error) {
	out := make([]SignerView, 0, len(rows))
	for _, r := range rows {
		name, err := crypt.DecryptString(ctx, r.NameEncrypted)
		if err != nil {
			return nil, err
		}
		email, err := crypt.DecryptString(ctx, r.EmailEncrypted)
		if err != nil {
			return nil, err
		}
		out = append(out, SignerView{
			Position: r.Position, Name: name, Email: email,
			Status: r.Status, SignedAt: r.SignedAt,
		})
	}

	return out, nil
}

// EventsFor returns the append-only audit trail for one signature request.
func EventsFor(ctx context.Context, firmID, requestID int64) ([]EventView, error) {
	rows, err := db.Select[EventView](ctx, `SELECT event.action, event.from_status, event.to_status,
		COALESCE(users.name, event.actor_pseudonym) AS actor,
		to_char(event.created_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS created_at
		FROM signature_events AS event
		LEFT JOIN users ON users.id = event.actor_user_id
		WHERE event.firm_id = ? AND event.request_id = ? ORDER BY event.id`, firmID, requestID)
	if err != nil {
		return nil, err
	}
	if rows == nil {
		return []EventView{}, nil
	}

	return rows, nil
}

// EligibleDocuments returns approved normal-confidentiality PDFs visible to the user and not in a sealed case.
func EligibleDocuments(ctx context.Context, firmID int64) ([]DocumentOption, error) {
	docs, err := model.Query[models.VaultDocument]().
		WhereEq("firm_id", firmID).
		WhereEq("lifecycle_state", models.StateAprovado).
		WhereEq("confidentiality_level", models.LevelNormal).
		WhereEq("mime_type", PDFMime).
		WhereNull("deleted_at").WhereNull("erased_at").
		OrderByDesc("id").Limit(200).Get(ctx)
	if err != nil {
		return nil, err
	}

	return filterEligibleDocs(ctx, firmID, docs)
}

func filterEligibleDocs(ctx context.Context, firmID int64, docs []models.VaultDocument) ([]DocumentOption, error) {
	out := []DocumentOption{}
	for _, doc := range docs {
		opt, ok, err := eligibleOption(ctx, firmID, doc)
		if err != nil {
			return nil, err
		}
		if ok {
			out = append(out, opt)
		}
	}

	return out, nil
}

func eligibleOption(ctx context.Context, firmID int64, doc models.VaultDocument) (DocumentOption, bool, error) {
	visible, err := vault.IsVisibleTo(ctx, &doc)
	if err != nil || !visible {
		return DocumentOption{}, false, err
	}
	if doc.LegalCaseID != nil {
		sealed, err := caseIsSealed(ctx, firmID, *doc.LegalCaseID)
		if err != nil || sealed {
			return DocumentOption{}, false, err
		}
	}
	title, err := vault.Title(ctx, &doc)

	return DocumentOption{ID: doc.ID, Title: title}, err == nil, err
}
