package payments

import (
	"context"
	"encoding/json"
	"errors"
	"math"

	"go.laravel.com/db"
	"go.laravel.com/laravel"

	"github.com/luisfelipeluis49/actaz/services/finance"
)

type inboxRow struct {
	ID           int64  `db:"id"`
	FirmID       int64  `db:"firm_id"`
	ConnectionID int64  `db:"connection_id"`
	Provider     string `db:"provider"`
	PayloadEnc   string `db:"payload_encrypted"`
	ClaimToken   string `db:"claim_token"`
}

type webhookChargeRow struct {
	ID         int64  `db:"id"`
	TitleID    int64  `db:"title_id"`
	Amount     int64  `db:"amount_cents"`
	Status     string `db:"status"`
	ProviderID string `db:"provider_charge_id"`
}

type webhookPayload struct {
	ID      string         `json:"id"`
	Event   string         `json:"event"`
	Payment webhookPayment `json:"payment"`
}

type webhookPayment struct {
	ID          string  `json:"id"`
	Value       float64 `json:"value"`
	Currency    string  `json:"currency"`
	BillingType string  `json:"billingType"`
}

// ReceiveWebhook stores a verified webhook payload in the inbox.
func ReceiveWebhook(ctx context.Context, conn Connection, payload map[string]any) error {
	eventID, _ := payload["id"].(string)
	if eventID == "" {
		return errors.New("missing event id")
	}
	raw, err := json.Marshal(payload)
	if err != nil {
		return err
	}
	enc, err := encryptStr(ctx, string(raw))
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, `INSERT INTO payment_webhook_inbox (firm_id, connection_id, provider, provider_event_id, payload_encrypted)
		VALUES (?, ?, ?, ?, ?) ON CONFLICT (firm_id, provider, provider_event_id) DO NOTHING`,
		conn.FirmID, conn.ID, conn.Provider, eventID, enc)

	return err
}

// ProcessWebhookInbox claims and processes pending webhook inbox items.
func ProcessWebhookInbox(ctx context.Context, provider PaymentProvider, limit int) (int, error) {
	items, err := claimWebhookItems(ctx, limit)
	if err != nil {
		return 0, err
	}
	processed := 0
	for _, item := range items {
		if err := processOneWebhook(ctx, item, provider); err != nil {
			return processed, err
		}
		processed++
	}

	return processed, nil
}

func claimWebhookItems(ctx context.Context, limit int) ([]inboxRow, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) ([]inboxRow, error) {
		return db.Select[inboxRow](ctx, `WITH picked AS (
			SELECT id FROM payment_webhook_inbox
			WHERE (status = 'pendente' AND next_attempt_at <= now())
			   OR (status = 'processando' AND processing_lease_until <= now())
			ORDER BY received_at, id LIMIT ? FOR UPDATE SKIP LOCKED
		)
		UPDATE payment_webhook_inbox i SET status = 'processando', claim_token = gen_random_uuid(),
			processing_lease_until = now() + interval '5 minutes'
		FROM picked WHERE i.id = picked.id
		RETURNING i.id, i.firm_id, i.connection_id, i.provider, i.payload_encrypted, i.claim_token::text AS claim_token`, limit)
	})
}

func processOneWebhook(ctx context.Context, item inboxRow, provider PaymentProvider) error {
	raw, err := decryptStr(ctx, item.PayloadEnc)
	if err != nil {
		return err
	}
	var payload webhookPayload
	if err := json.Unmarshal([]byte(raw), &payload); err != nil {
		return err
	}
	if payload.Event != "PAYMENT_RECEIVED" {
		return markWebhookStatus(ctx, item, "ignorado", nil)
	}

	return handlePaymentReceived(ctx, item, payload, provider)
}

func handlePaymentReceived(ctx context.Context, item inboxRow, payload webhookPayload, provider PaymentProvider) error {
	charge, conn, err := loadWebhookChargeAndConn(ctx, item, payload.Payment.ID)
	if err != nil {
		return err
	}
	creds, err := decryptCreds(ctx, conn)
	if err != nil {
		return err
	}
	pCharge, err := provider.GetCharge(ctx, creds, payload.Payment.ID)
	if err != nil {
		return err
	}

	return settleWebhookChargeTx(ctx, item, conn, charge, pCharge)
}

func loadWebhookChargeAndConn(ctx context.Context, item inboxRow, providerChargeID string) (webhookChargeRow, Connection, error) {
	charges, err := db.Select[webhookChargeRow](ctx, `SELECT id, title_id, amount_cents, status, provider_charge_id
		FROM finance_charges WHERE firm_id = ? AND connection_id = ? AND provider = ? AND provider_charge_id = ? ORDER BY id DESC LIMIT 1`,
		item.FirmID, item.ConnectionID, item.Provider, providerChargeID)
	if err != nil || len(charges) == 0 {
		return webhookChargeRow{}, Connection{}, notFoundOrErr(err)
	}
	conns, err := db.Select[Connection](ctx, `SELECT id, public_id::text AS public_id, firm_id, provider, environment,
		credentials_encrypted, webhook_token_encrypted, settlement_account_id, credential_version, status
		FROM payment_provider_connections WHERE firm_id = ? AND id = ?`, item.FirmID, item.ConnectionID)
	if err != nil || len(conns) == 0 {
		return webhookChargeRow{}, Connection{}, notFoundOrErr(err)
	}

	return charges[0], conns[0], nil
}

func settleWebhookChargeTx(ctx context.Context, item inboxRow, conn Connection, charge webhookChargeRow, pCharge ProviderCharge) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		createdBy, userID, err := loadFirmMemberForWebhook(ctx, item.FirmID)
		if err != nil {
			return err
		}
		paidOn, netCents := webhookSettlementDetails(charge, pCharge)
		settlement := finance.NewSettlement{
			AccountID: conn.SettlementAccountID, PrincipalCents: charge.Amount,
			PaidOn: paidOn, CreatedBy: createdBy, AuditUserID: userID,
		}
		prov := finance.ProviderSettlement{
			Provider: conn.Provider, ProviderPaymentID: paymentIDOf(pCharge),
			ChargeID: charge.ID, NetCents: netCents,
		}
		if _, err := finance.SettleProviderChargeInTransaction(ctx, item.FirmID, charge.TitleID, settlement, prov); err != nil {
			return err
		}
		if _, err := db.Exec(ctx, "SELECT set_config('actaz.finance_charge_status', 'on', true)"); err != nil {
			return err
		}
		if _, err := db.Exec(ctx, "UPDATE finance_charges SET status = 'recebido', updated_at = now() WHERE firm_id = ? AND id = ?", item.FirmID, charge.ID); err != nil {
			return err
		}

		return markWebhookStatus(ctx, item, "processado", &charge.ID)
	})
}

func loadFirmMemberForWebhook(ctx context.Context, firmID int64) (int64, int64, error) {
	type memRow struct {
		ID     int64 `db:"id"`
		UserID int64 `db:"user_id"`
	}
	rows, err := db.Select[memRow](ctx, "SELECT id, user_id FROM firm_user WHERE firm_id = ? AND active ORDER BY id LIMIT 1", firmID)
	if err != nil || len(rows) == 0 {
		return 0, 0, notFoundOrErr(err)
	}

	return rows[0].ID, rows[0].UserID, nil
}

func webhookSettlementDetails(charge webhookChargeRow, pCharge ProviderCharge) (string, int64) {
	paidOn := laravel.Now().Format("2006-01-02")
	if pCharge.PaidOn != nil {
		paidOn = *pCharge.PaidOn
	}
	netCents := charge.Amount
	if pCharge.NetCents != nil {
		netCents = int64(math.Round(float64(*pCharge.NetCents)))
	}

	return paidOn, netCents
}

func paymentIDOf(pCharge ProviderCharge) string {
	if pCharge.PaymentID != nil {
		return *pCharge.PaymentID
	}

	return pCharge.ID
}

func markWebhookStatus(ctx context.Context, item inboxRow, status string, chargeID *int64) error {
	_, err := db.Exec(ctx, `UPDATE payment_webhook_inbox SET status = ?, charge_id = ?, attempts = attempts + 1,
		processed_at = now(), processing_lease_until = NULL, claim_token = NULL, last_error_code = NULL
		WHERE id = ? AND claim_token = ?::uuid`, status, chargeID, item.ID, item.ClaimToken)

	return err
}
