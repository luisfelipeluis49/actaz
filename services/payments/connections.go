package payments

import (
	"context"
	"crypto/subtle"
	"encoding/json"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/brdocuments"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// SavePayerDocument stores an encrypted CPF or CNPJ for a contact.
func SavePayerDocument(ctx context.Context, firmID, contactID int64, kind, document string, updatedBy, auditUserID int64) error {
	digits, ok := validDocument(kind, document)
	if !ok {
		return httperr.Field("document", "Informe um CPF ou CNPJ válido.")
	}
	encrypted, err := encryptStr(ctx, digits)
	if err != nil {
		return err
	}

	return db.Transaction(ctx, func(ctx context.Context) error {
		return upsertPayerDoc(ctx, firmID, contactID, kind, encrypted, updatedBy, auditUserID)
	})
}

func validDocument(kind, document string) (string, bool) {
	switch kind {
	case "cpf":
		return brdocuments.ParseCPF(document)
	case "cnpj":
		return brdocuments.ParseCNPJ(document)
	default:
		return "", false
	}
}

func upsertPayerDoc(ctx context.Context, firmID, contactID int64, kind, encrypted string, updatedBy, auditUserID int64) error {
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id = ? FOR SHARE", firmID, contactID)
	if err != nil || len(rows) == 0 {
		return notFoundOrErr(err)
	}
	if _, err := db.Exec(ctx, `INSERT INTO finance_contact_documents (firm_id, contact_id, document_kind, document_encrypted, updated_by)
		VALUES (?, ?, ?, ?, ?) ON CONFLICT (firm_id, contact_id) DO UPDATE SET
		document_kind = EXCLUDED.document_kind, document_encrypted = EXCLUDED.document_encrypted,
		updated_by = EXCLUDED.updated_by, updated_at = now()`, firmID, contactID, kind, encrypted, updatedBy); err != nil {
		return err
	}

	return finance.AuditTx(ctx, firmID, auditUserID, "finance.payer_document.updated", "Contact", &contactID, map[string]any{"kind": kind})
}

// CreateConnection creates a payment provider connection and returns (connectionID, revealID).
func CreateConnection(ctx context.Context, firmID int64, provider, env string, creds Credentials, accountID, createdBy, auditUserID int64) (int64, string, error) {
	if provider != "asaas" {
		return 0, "", httperr.Field("provider", "A integração Efí estará disponível em breve.")
	}
	if env != "sandbox" && env != "producao" {
		return 0, "", httperr.Field("environment", "Selecione um ambiente válido.")
	}
	creds.Environment = env
	credsJSON, _ := json.Marshal(creds)
	encCreds, err := encryptStr(ctx, string(credsJSON))
	if err != nil {
		return 0, "", err
	}

	return insertConnectionTx(ctx, firmID, provider, env, encCreds, accountID, createdBy, auditUserID)
}

func insertConnectionTx(ctx context.Context, firmID int64, provider, env, encCreds string, accountID, createdBy, auditUserID int64) (int64, string, error) {
	token, err := randomUUID(ctx)
	if err != nil {
		return 0, "", err
	}
	encToken, err := encryptStr(ctx, token)
	if err != nil {
		return 0, "", err
	}
	type res struct {
		ID       int64
		RevealID string
	}
	out, err := db.TransactionValue(ctx, func(ctx context.Context) (res, error) {
		if err := ensureBankAccount(ctx, firmID, accountID); err != nil {
			return res{}, err
		}
		id, err := insertConnRow(ctx, firmID, provider, env, encCreds, encToken, accountID, createdBy)
		if err != nil {
			return res{}, err
		}
		_ = finance.AuditTx(ctx, firmID, auditUserID, "finance.payment_connection.created", "PaymentProviderConnection", &id, map[string]any{"kind": provider})
		revID, err := storeSecretRevealTx(ctx, firmID, id, auditUserID, token)

		return res{ID: id, RevealID: revID}, err
	})

	return out.ID, out.RevealID, err
}

func ensureBankAccount(ctx context.Context, firmID, accountID int64) error {
	type row struct {
		Kind   string `db:"kind"`
		Active bool   `db:"active"`
	}
	rows, err := db.Select[row](ctx, "SELECT kind, active FROM finance_accounts WHERE firm_id = ? AND id = ? FOR SHARE", firmID, accountID)
	if err != nil || len(rows) == 0 {
		return notFoundOrErr(err)
	}
	if rows[0].Kind != "banco" || !rows[0].Active {
		return httperr.Field("settlement_account_id", "Selecione uma conta bancária ativa para os recebimentos.")
	}

	return nil
}

func insertConnRow(ctx context.Context, firmID int64, provider, env, encCreds, encToken string, accountID, createdBy int64) (int64, error) {
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, `INSERT INTO payment_provider_connections
		(firm_id, provider, environment, credentials_encrypted, webhook_token_encrypted, settlement_account_id, created_by)
		VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING id`,
		firmID, provider, env, encCreds, encToken, accountID, createdBy)
	if err != nil || len(rows) == 0 {
		return 0, err
	}

	return rows[0].ID, nil
}

func storeSecretRevealTx(ctx context.Context, firmID, connID, actorUserID int64, secret string) (string, error) {
	id, err := randomUUID(ctx)
	if err != nil {
		return "", err
	}
	encSecret, err := encryptStr(ctx, secret)
	if err != nil {
		return "", err
	}
	_, err = db.Exec(ctx, `INSERT INTO payment_secret_reveals (id, firm_id, connection_id, actor_user_id, secret_encrypted)
		VALUES (?::uuid, ?, ?, ?, ?)`, id, firmID, connID, actorUserID, encSecret)

	return id, err
}

// ConsumeSecretReveal consumes a one-time secret reveal and returns (secret, connectionPublicID).
func ConsumeSecretReveal(ctx context.Context, firmID, actorUserID int64, revealID string) (string, string, error) {
	type row struct {
		Secret   string `db:"secret_encrypted"`
		PublicID string `db:"public_id"`
	}
	var out row
	err := db.Transaction(ctx, func(ctx context.Context) error {
		rows, err := db.Select[row](ctx, `UPDATE payment_secret_reveals r SET consumed_at = now()
			FROM payment_provider_connections p
			WHERE r.firm_id = ? AND r.id = ?::uuid AND r.actor_user_id = ? AND r.consumed_at IS NULL AND r.expires_at > now()
			AND p.firm_id = r.firm_id AND p.id = r.connection_id
			RETURNING r.secret_encrypted, p.public_id::text AS public_id`, firmID, revealID, actorUserID)
		if err != nil || len(rows) == 0 {
			return notFoundOrErr(err)
		}
		out = rows[0]

		return nil
	})
	if err != nil {
		return "", "", err
	}
	secret, err := decryptStr(ctx, out.Secret)

	return secret, out.PublicID, err
}

// AuthenticateWebhook validates publicID and token and returns the Connection.
func AuthenticateWebhook(ctx context.Context, publicID, token string) (Connection, error) {
	rows, err := db.Select[Connection](ctx, `SELECT id, public_id::text AS public_id, firm_id, provider, environment,
		credentials_encrypted, webhook_token_encrypted, settlement_account_id, credential_version, status
		FROM payment_provider_connections WHERE public_id::text = ?`, publicID)
	if err != nil || len(rows) == 0 {
		return Connection{}, httperr.Forbidden()
	}
	conn := rows[0]
	expected, err := decryptStr(ctx, conn.WebhookTokenEnc)
	if err != nil || conn.Provider != "asaas" || subtle.ConstantTimeCompare([]byte(expected), []byte(token)) != 1 {
		return Connection{}, httperr.Forbidden()
	}

	return conn, nil
}

func randomUUID(ctx context.Context) (string, error) {
	type uRow struct {
		ID string `db:"id"`
	}
	rows, err := db.Select[uRow](ctx, "SELECT gen_random_uuid()::text AS id")
	if err != nil || len(rows) == 0 {
		return "", err
	}

	return rows[0].ID, nil
}

func encryptStr(ctx context.Context, s string) (string, error) {
	enc, err := crypt.From(ctx)
	if err != nil {
		return "", err
	}

	return crypt.NewEncrypted(s).Encrypt(enc)
}

func decryptStr(ctx context.Context, payload string) (string, error) {
	enc, err := crypt.From(ctx)
	if err != nil {
		return "", err
	}
	var dec crypt.Encrypted[string]
	if err := dec.Decrypt(enc, payload); err != nil {
		return "", err
	}

	return dec.Value, nil
}

func decryptCreds(ctx context.Context, conn Connection) (Credentials, error) {
	raw, err := decryptStr(ctx, conn.CredentialsEnc)
	if err != nil {
		return Credentials{}, err
	}
	var creds Credentials
	err = json.Unmarshal([]byte(strings.TrimSpace(raw)), &creds)

	return creds, err
}

func notFoundOrErr(err error) error {
	if err != nil {
		return err
	}

	return httperr.NotFound()
}
