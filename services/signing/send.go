package signing

import (
	"context"
	"crypto/rand"
	"crypto/subtle"
	"encoding/hex"
	"fmt"
	"net/http"
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

type sendClaim struct {
	documentID int64
	signers    []OutboundSigner
}

func newSecret() (string, error) {
	buf := make([]byte, 32)
	if _, err := rand.Read(buf); err != nil {
		return "", err
	}

	return hex.EncodeToString(buf), nil
}

// Send claims a pending request under lock, sends the pinned PDF bytes to signer,
// and records sent (or failed on error).
func Send(ctx context.Context, firmID, actorUserID, id, expectedRevision int64, confirmedSHA256 string, signer Signer, appURL string) error {
	confirmed := strings.TrimSpace(confirmedSHA256)
	claim, err := db.TransactionValue(ctx, func(ctx context.Context) (sendClaim, error) {
		return claimForSend(ctx, firmID, actorUserID, id, expectedRevision, confirmed)
	})
	if err != nil {
		return err
	}
	pdf, err := readPinnedPDF(ctx, firmID, id, actorUserID, claim.documentID, confirmed)
	if err != nil {
		return err
	}

	return dispatchToProvider(ctx, firmID, actorUserID, id, pdf, claim.signers, signer, appURL)
}

func claimForSend(ctx context.Context, firmID, actorUserID, id, expectedRevision int64, confirmed string) (sendClaim, error) {
	row, err := lockRequest(ctx, firmID, id)
	if err != nil {
		return sendClaim{}, err
	}
	if err := verifyPendingSendable(ctx, firmID, row, expectedRevision, confirmed); err != nil {
		return sendClaim{}, err
	}
	signers, err := loadSigners(ctx, firmID, id)
	if err != nil {
		return sendClaim{}, err
	}
	if err := markSendingInTx(ctx, firmID, id, actorUserID); err != nil {
		return sendClaim{}, err
	}

	return sendClaim{documentID: *row.VaultDocumentID, signers: signers}, nil
}

func verifyPendingSendable(ctx context.Context, firmID int64, row requestRow, expectedRevision int64, confirmed string) error {
	if err := checkRevision(row, expectedRevision); err != nil {
		return err
	}
	if row.Status != models.SignatureStatusPending {
		return conflictErr("Esta solicitação já foi enviada ou encerrada.")
	}
	if subtle.ConstantTimeCompare([]byte(row.PreSignSHA256), []byte(confirmed)) != 1 {
		return invalidField("confirmed_sha256", "A impressão digital (SHA-256) confirmada não confere com o documento.")
	}

	return verifyDocumentMatchesPin(ctx, firmID, row)
}

func changedSincePin(doc documentLock, row requestRow) bool {
	return doc.LifecycleState != models.StateAprovado || doc.CurrentVersionNumber != row.VaultVersionNumber || doc.SHA256 != row.PreSignSHA256
}

func lockPinnedDocument(ctx context.Context, firmID int64, row requestRow) (*documentLock, error) {
	if row.VaultDocumentID == nil {
		return nil, conflictErr("O documento desta solicitação foi removido do Cofre.")
	}
	doc, err := lockDocument(ctx, firmID, *row.VaultDocumentID)
	if err == nil && doc == nil {
		return nil, conflictErr("O documento desta solicitação foi removido do Cofre.")
	}
	return doc, err
}

func verifyDocumentMatchesPin(ctx context.Context, firmID int64, row requestRow) error {
	doc, err := lockPinnedDocument(ctx, firmID, row)
	if err != nil {
		return err
	}
	if ok, err := documentIsSendable(ctx, *doc); err != nil || !ok {
		if err != nil {
			return err
		}
		return httperr.NotFound()
	}
	if changedSincePin(*doc, row) {
		return conflictErr("O documento mudou desde a criação desta solicitação. Crie uma nova solicitação.")
	}
	return nil
}

func markSendingInTx(ctx context.Context, firmID, id, actorUserID int64) error {
	now := date.Now(ctx).UTC()
	sending := models.SignatureStatusSending
	pending := models.SignatureStatusPending
	if _, err := db.Exec(ctx, `UPDATE signature_requests SET status = ?, sent_by_user_id = ?,
		revision = revision + 1, updated_at = ? WHERE firm_id = ? AND id = ?`,
		sending, actorUserID, now, firmID, id); err != nil {
		return err
	}

	return logEvent(ctx, firmID, id, "envio_iniciado", &pending, &sending, &actorUserID)
}

func readPinnedPDF(ctx context.Context, firmID, id, actorUserID, documentID int64, confirmed string) ([]byte, error) {
	doc, err := model.Query[models.VaultDocument]().
		WhereEq("firm_id", firmID).WhereEq("id", documentID).First(ctx)
	if err != nil {
		_ = markFailed(ctx, firmID, id, "falha_leitura", &actorUserID)
		return nil, &web.Error{Status: http.StatusInternalServerError, Message: "Não foi possível preparar o documento para assinatura."}
	}
	bytes, err := vault.Contents(ctx, &doc)
	if err != nil || SHA256Hex(bytes) != confirmed {
		_ = markFailed(ctx, firmID, id, "falha_leitura", &actorUserID)
		return nil, &web.Error{Status: http.StatusInternalServerError, Message: "Não foi possível preparar o documento para assinatura."}
	}

	return bytes, nil
}

func dispatchToProvider(ctx context.Context, firmID, actorUserID, id int64, pdf []byte, signers []OutboundSigner, signer Signer, appURL string) error {
	secret, err := newSecret()
	if err != nil {
		_ = markFailed(ctx, firmID, id, "falha_envio", &actorUserID)
		return err
	}
	callbackURL := fmt.Sprintf("%s/webhooks/assinaturas/zapsign?secret=%s", strings.TrimRight(appURL, "/"), secret)
	providerRef, sendErr := signer.Send(ctx, OutboundDocument{
		PDF: pdf, ExternalRef: fmt.Sprintf("actaz-assinatura-%d", id),
		Signers: signers, CallbackURL: callbackURL,
	})
	if sendErr != nil {
		_ = markFailed(ctx, firmID, id, "falha_envio", &actorUserID)
		return sendErr
	}

	return recordSent(ctx, firmID, actorUserID, id, signer.Provider(), providerRef, SHA256Hex([]byte(secret)))
}

func recordSent(ctx context.Context, firmID, actorUserID, id int64, provider, providerRef, tokenHash string) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		now := date.Now(ctx).UTC()
		sentStatus, sending := models.SignatureStatusSent, models.SignatureStatusSending
		if _, err := db.Exec(ctx, `UPDATE signature_requests SET status = ?, provider = ?, provider_ref = ?,
			callback_token_sha256 = ?, sent_at = ?, revision = revision + 1, updated_at = ?
			WHERE firm_id = ? AND id = ? AND status = ?`,
			sentStatus, provider, providerRef, tokenHash, now, now, firmID, id, sending); err != nil {
			return err
		}
		if err := logEvent(ctx, firmID, id, "enviada", &sending, &sentStatus, &actorUserID); err != nil {
			return err
		}
		_, err := models.RecordActivity(ctx, models.Activity{
			FirmID: &firmID, UserID: &actorUserID, Action: "signature.sent",
			SubjectType: SubjectType, SubjectID: &id, Metadata: map[string]any{"provider": provider},
		})
		return err
	})
}

func markFailed(ctx context.Context, firmID, id int64, reason string, actorUserID *int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		row, err := lockRequest(ctx, firmID, id)
		if err != nil {
			return err
		}
		if models.IsSignatureTerminal(row.Status) {
			return nil
		}

		return markFailedInTx(ctx, firmID, id, row.Status, reason, actorUserID)
	})
}

func markFailedInTx(ctx context.Context, firmID, id int64, from, reason string, actorUserID *int64) error {
	now := date.Now(ctx).UTC()
	failed := models.SignatureStatusFailed
	if _, err := db.Exec(ctx, `UPDATE signature_requests SET status = ?, revision = revision + 1, updated_at = ?
		WHERE firm_id = ? AND id = ?`, failed, now, firmID, id); err != nil {
		return err
	}

	return logEvent(ctx, firmID, id, reason, &from, &failed, actorUserID)
}

// SweepStaleSending marks requests stuck in `sending` beyond StaleSendingMinutes as failed.
func SweepStaleSending(ctx context.Context) (int64, error) {
	type pair struct{ FirmID, ID int64 }
	cutoff := date.Now(ctx).UTC().Add(-StaleSendingMinutes * 60 * 1e9)
	stale, err := db.Select[pair](ctx, `SELECT firm_id, id FROM signature_requests
		WHERE status = 'sending' AND updated_at < ? ORDER BY id LIMIT 500`, cutoff)
	if err != nil {
		return 0, err
	}
	var count int64
	for _, item := range stale {
		marked, err := sweepOneStale(ctx, item.FirmID, item.ID, cutoff)
		if err != nil {
			return count, err
		}
		if marked {
			count++
		}
	}
	return count, nil
}

func sweepOneStale(ctx context.Context, firmID, id int64, cutoff any) (bool, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (bool, error) {
		row, err := lockRequest(ctx, firmID, id)
		if err != nil || row.Status != models.SignatureStatusSending {
			return false, err
		}
		stillStale, err := db.SelectOne[bool](ctx, `SELECT updated_at < ? FROM signature_requests
			WHERE firm_id = ? AND id = ?`, cutoff, firmID, id)
		if err != nil || !stillStale {
			return false, err
		}
		if err := markFailedInTx(ctx, firmID, id, models.SignatureStatusSending, "envio_expirado", nil); err != nil {
			return false, err
		}

		return true, nil
	})
}
