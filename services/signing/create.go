package signing

import (
	"context"
	"database/sql"
	"errors"
	"strings"
	"unicode"
	"unicode/utf8"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type sealedSigner struct {
	nameEnc   string
	emailEnc  string
	emailLow  string
	contactID *int64
}

func validEmail(email string) bool {
	at := strings.IndexByte(email, '@')
	if at <= 0 || strings.ContainsRune(email[at+1:], '@') || len(email) > 254 {
		return false
	}
	domain := email[at+1:]
	if !strings.ContainsRune(domain, '.') || strings.HasPrefix(domain, ".") || strings.HasSuffix(domain, ".") {
		return false
	}

	return !strings.ContainsFunc(email, unicode.IsSpace)
}

func validateSigners(signers []NewSigner) error {
	if len(signers) == 0 {
		return invalidField("signers", "Adicione pelo menos um signatário.")
	}
	if len(signers) > models.MaxSignatureSigners {
		return invalidField("signers", "Cada solicitação aceita até 10 signatários.")
	}
	for _, s := range signers {
		name := strings.TrimSpace(s.Name)
		if name == "" || utf8.RuneCountInString(name) > 120 {
			return invalidField("signers", "Informe o nome de cada signatário (até 120 caracteres).")
		}
		if !validEmail(strings.TrimSpace(s.Email)) {
			return invalidField("signers", "Informe um e-mail válido para cada signatário.")
		}
	}

	return nil
}

func sealSigners(ctx context.Context, signers []NewSigner) ([]sealedSigner, error) {
	out := make([]sealedSigner, 0, len(signers))
	for _, s := range signers {
		nameEnc, err := crypt.EncryptString(ctx, strings.TrimSpace(s.Name))
		if err != nil {
			return nil, err
		}
		emailTrim := strings.TrimSpace(s.Email)
		emailEnc, err := crypt.EncryptString(ctx, emailTrim)
		if err != nil {
			return nil, err
		}
		out = append(out, sealedSigner{
			nameEnc: nameEnc, emailEnc: emailEnc,
			emailLow: strings.ToLower(emailTrim), contactID: s.ContactID,
		})
	}

	return out, nil
}

func resolveSignerContact(ctx context.Context, firmID int64, explicit *int64, emailLower string) (*int64, error) {
	if explicit != nil {
		return resolveExplicitContact(ctx, firmID, *explicit)
	}
	id, err := db.SelectOne[int64](ctx, `SELECT id FROM contacts
		WHERE firm_id = ? AND anonymized_at IS NULL AND lower(email) = ? ORDER BY id LIMIT 1`,
		firmID, emailLower)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}

	return &id, nil
}

func resolveExplicitContact(ctx context.Context, firmID, contactID int64) (*int64, error) {
	id, err := db.SelectOne[int64](ctx, `SELECT id FROM contacts WHERE firm_id = ? AND id = ?`, firmID, contactID)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, invalidField("signers", "Contato do signatário não encontrado.")
	}
	if err != nil {
		return nil, err
	}

	return &id, nil
}

// Create creates a pending signature request for an approved Vault PDF.
func Create(ctx context.Context, firmID, actorUserID, documentID int64, signers []NewSigner) (int64, error) {
	if err := validateSigners(signers); err != nil {
		return 0, err
	}
	sealed, err := sealSigners(ctx, signers)
	if err != nil {
		return 0, err
	}

	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return createInTx(ctx, firmID, actorUserID, documentID, sealed)
	})
}

func createInTx(ctx context.Context, firmID, actorUserID, documentID int64, sealed []sealedSigner) (int64, error) {
	doc, err := lockSendablePDF(ctx, firmID, documentID)
	if err != nil {
		return 0, err
	}
	reqID, err := insertRequestRow(ctx, firmID, actorUserID, documentID, doc)
	if err != nil {
		return 0, err
	}
	if err := insertSignerRows(ctx, firmID, reqID, sealed); err != nil {
		return 0, err
	}

	return recordCreatedTrail(ctx, firmID, actorUserID, reqID, len(sealed))
}

func lockSendablePDF(ctx context.Context, firmID, documentID int64) (documentLock, error) {
	doc, err := lockDocument(ctx, firmID, documentID)
	if err != nil {
		return documentLock{}, err
	}
	if doc == nil {
		return documentLock{}, httperr.NotFound()
	}
	if ok, err := documentIsSendable(ctx, *doc); err != nil || !ok {
		if err != nil {
			return documentLock{}, err
		}
		return documentLock{}, httperr.NotFound()
	}
	return *doc, sendableFormatError(*doc)
}

func sendableFormatError(doc documentLock) error {
	if doc.MimeType != PDFMime {
		return invalidField("vault_document_id", "Envie para assinatura apenas documentos em PDF.")
	}
	if doc.LifecycleState != models.StateAprovado {
		return invalidField("vault_document_id", "Só documentos aprovados podem ser enviados para assinatura.")
	}
	return nil
}

func insertRequestRow(ctx context.Context, firmID, actorUserID, documentID int64, doc documentLock) (int64, error) {
	now := date.Now(ctx).UTC()
	return db.SelectOne[int64](ctx, `INSERT INTO signature_requests
		(firm_id, vault_document_id, vault_version_number, pre_sign_sha256, status, created_by_user_id, created_at, updated_at)
		VALUES (?, ?, ?, ?, 'pending', ?, ?, ?) RETURNING id`,
		firmID, documentID, doc.CurrentVersionNumber, doc.SHA256, actorUserID, now, now)
}

func insertSignerRows(ctx context.Context, firmID, reqID int64, sealed []sealedSigner) error {
	now := date.Now(ctx).UTC()
	for idx, s := range sealed {
		cid, err := resolveSignerContact(ctx, firmID, s.contactID, s.emailLow)
		if err != nil {
			return err
		}
		if _, err := db.Exec(ctx, `INSERT INTO signature_signers
			(firm_id, request_id, position, name_encrypted, email_encrypted, contact_id, created_at)
			VALUES (?, ?, ?, ?, ?, ?, ?)`,
			firmID, reqID, idx+1, s.nameEnc, s.emailEnc, cid, now); err != nil {
			return err
		}
	}

	return nil
}

func recordCreatedTrail(ctx context.Context, firmID, actorUserID, reqID int64, count int) (int64, error) {
	pending := models.SignatureStatusPending
	if err := logEvent(ctx, firmID, reqID, "criada", nil, &pending, &actorUserID); err != nil {
		return 0, err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "signature.created",
		SubjectType: SubjectType, SubjectID: &reqID, Metadata: map[string]any{"signers": count},
	})

	return reqID, err
}
