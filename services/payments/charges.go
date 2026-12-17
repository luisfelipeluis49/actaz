package payments

import (
	"context"
	"fmt"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type chargeSetup struct {
	Conn      Connection
	Creds     Credentials
	ChargeID  int64
	Input     NewCharge
	Provider  *string
}

type chargeTitleRow struct {
	AmountCents     int64   `db:"amount_cents"`
	Status          string  `db:"status"`
	Kind            string  `db:"kind"`
	CompetenceMonth string  `db:"competence_month"`
	ContactID       *int64  `db:"contact_id"`
	ContactName     *string `db:"contact_name"`
	ContactType     *string `db:"contact_type"`
}

// CreateCharge creates a finance_charges record and registers it with the provider.
func CreateCharge(ctx context.Context, firmID, titleID int64, kind string, amountCents *int64, dueOn string, provider PaymentProvider, auditUserID int64) (int64, error) {
	if kind != "boleto" && kind != "pix" {
		return 0, httperr.Field("kind", "Selecione boleto ou PIX.")
	}
	setup, err := prepareChargeTx(ctx, firmID, titleID, kind, amountCents, dueOn, auditUserID)
	if err != nil {
		return 0, err
	}
	pCharge, err := provider.CreateCharge(ctx, setup.Creds, setup.Input)
	if err != nil {
		return 0, err
	}
	err = persistProviderCharge(ctx, firmID, setup.ChargeID, pCharge)

	return setup.ChargeID, err
}

func prepareChargeTx(ctx context.Context, firmID, titleID int64, kind string, amountCents *int64, dueOn string, auditUserID int64) (chargeSetup, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (chargeSetup, error) {
		conn, creds, err := loadActiveConnection(ctx, firmID)
		if err != nil {
			return chargeSetup{}, err
		}
		title, doc, amt, err := loadChargeTitleAndDoc(ctx, firmID, titleID, amountCents)
		if err != nil {
			return chargeSetup{}, err
		}
		chargeID, extRef, err := insertChargeRow(ctx, firmID, conn, titleID, kind, amt, dueOn, title, doc, auditUserID)
		if err != nil {
			return chargeSetup{}, err
		}

		return buildChargeSetup(conn, creds, chargeID, extRef, titleID, amt, dueOn, kind, title, doc), nil
	})
}

func loadActiveConnection(ctx context.Context, firmID int64) (Connection, Credentials, error) {
	rows, err := db.Select[Connection](ctx, `SELECT id, public_id::text AS public_id, firm_id, provider, environment,
		credentials_encrypted, webhook_token_encrypted, settlement_account_id, credential_version, status
		FROM payment_provider_connections WHERE firm_id = ? AND status = 'active' FOR SHARE`, firmID)
	if err != nil || len(rows) == 0 {
		return Connection{}, Credentials{}, notFoundOrErr(err)
	}
	creds, err := decryptCreds(ctx, rows[0])

	return rows[0], creds, err
}

func loadChargeTitleAndDoc(ctx context.Context, firmID, titleID int64, amountCents *int64) (chargeTitleRow, string, int64, error) {
	rows, err := db.Select[chargeTitleRow](ctx, `SELECT t.amount_cents, t.status, t.kind, t.competence_month::text AS competence_month,
		l.contact_id, c.name AS contact_name, c.contact_type
		FROM finance_titles t LEFT JOIN finance_title_links l ON l.firm_id = t.firm_id AND l.title_id = t.id
		LEFT JOIN contacts c ON c.firm_id = l.firm_id AND c.id = l.contact_id
		WHERE t.firm_id = ? AND t.id = ? FOR UPDATE OF t`, firmID, titleID)
	if err != nil || len(rows) == 0 {
		return chargeTitleRow{}, "", 0, notFoundOrErr(err)
	}
	title := rows[0]
	if title.Kind != "receber" || (title.Status != "aberto" && title.Status != "parcial") || title.ContactID == nil {
		return chargeTitleRow{}, "", 0, httperr.Field("title_id", "A cobrança só pode ser criada para um título a receber em aberto ou parcial.")
	}
	doc, err := loadPayerDoc(ctx, firmID, *title.ContactID)
	if err != nil {
		return chargeTitleRow{}, "", 0, err
	}
	amt := computeChargeAmount(title.AmountCents, amountCents)

	return title, doc, amt, nil
}

func loadPayerDoc(ctx context.Context, firmID, contactID int64) (string, error) {
	type docRow struct {
		Doc string `db:"document_encrypted"`
	}
	rows, err := db.Select[docRow](ctx, "SELECT document_encrypted FROM finance_contact_documents WHERE firm_id = ? AND contact_id = ?", firmID, contactID)
	if err != nil {
		return "", err
	}
	if len(rows) == 0 {
		return "", httperr.Field("document", "Complete o CPF ou CNPJ do contato antes de gerar a cobrança.")
	}

	return decryptStr(ctx, rows[0].Doc)
}

func computeChargeAmount(totalCents int64, requested *int64) int64 {
	if requested != nil {
		return *requested
	}

	return totalCents
}

func insertChargeRow(ctx context.Context, firmID int64, conn Connection, titleID int64, kind string, amt int64, dueOn string, title chargeTitleRow, doc string, auditUserID int64) (int64, string, error) {
	nameEnc, err := encryptStr(ctx, *title.ContactName)
	if err != nil {
		return 0, "", err
	}
	docEnc, err := encryptStr(ctx, doc)
	if err != nil {
		return 0, "", err
	}
	desc := fmt.Sprintf("Honorários advocatícios — Título nº %d — Ref. %s/%s", titleID, title.CompetenceMonth[5:7], title.CompetenceMonth[0:4])
	id, err := execInsertCharge(ctx, firmID, conn, titleID, kind, amt, dueOn, desc, *title.ContactID, nameEnc, docEnc)
	if err != nil {
		return 0, "", err
	}
	extRef := fmt.Sprintf("actaz-finance-charge-%d", id)
	_, err = db.Exec(ctx, "UPDATE finance_charges SET external_reference = ? WHERE firm_id = ? AND id = ?", extRef, firmID, id)
	_ = finance.AuditTx(ctx, firmID, auditUserID, "finance.charge.created", "FinanceCharge", &id, map[string]any{"kind": kind})

	return id, extRef, err
}

func execInsertCharge(ctx context.Context, firmID int64, conn Connection, titleID int64, kind string, amt int64, dueOn, desc string, contactID int64, nameEnc, docEnc string) (int64, error) {
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, `INSERT INTO finance_charges (firm_id, connection_id, title_id, provider, kind, amount_cents, due_on,
		status, payment_payload_encrypted, generic_description, contact_id, payer_name_encrypted, payer_document_encrypted,
		multa_bps_snapshot, encargos_mode_snapshot, interest_monthly_bps_snapshot, credential_version_snapshot)
		VALUES (?, ?, ?, ?, ?, ?, ?::date, 'criando', NULL, ?, ?, ?, ?, 0, 'legal', 0, ?) RETURNING id`,
		firmID, conn.ID, titleID, conn.Provider, kind, amt, dueOn, desc, contactID, nameEnc, docEnc, conn.CredentialVersion)
	if err != nil || len(rows) == 0 {
		return 0, err
	}

	return rows[0].ID, nil
}

func buildChargeSetup(conn Connection, creds Credentials, chargeID int64, extRef string, titleID, amt int64, dueOn, kind string, title chargeTitleRow, doc string) chargeSetup {
	desc := fmt.Sprintf("Honorários advocatícios — Título nº %d — Ref. %s/%s", titleID, title.CompetenceMonth[5:7], title.CompetenceMonth[0:4])

	return chargeSetup{
		Conn: conn, Creds: creds, ChargeID: chargeID,
		Input: NewCharge{
			LocalChargeID: chargeID, ExternalReference: extRef, TitleID: titleID, AmountCents: amt,
			DueOn: dueOn, Kind: kind, Description: desc,
			Payer: Payer{Name: *title.ContactName, Document: doc},
		},
	}
}

func persistProviderCharge(ctx context.Context, firmID, chargeID int64, pCharge ProviderCharge) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		if _, err := db.Exec(ctx, "SELECT set_config('actaz.finance_charge_status', 'on', true)"); err != nil {
			return err
		}
		_, err := db.Exec(ctx, `UPDATE finance_charges SET provider_charge_id = ?, status = 'pendente', updated_at = now()
			WHERE firm_id = ? AND id = ?`, pCharge.ID, firmID, chargeID)

		return err
	})
}

// CancelTitleChargesTx marks active charges on a cancelled title as cancelamento_pendente.
func CancelTitleChargesTx(ctx context.Context, firmID, titleID int64) error {
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, `SELECT id FROM finance_charges WHERE firm_id = ? AND title_id = ?
		AND status IN ('criando','aguardando_dados','pendente','confirmado','erro') ORDER BY id FOR UPDATE`, firmID, titleID)
	if err != nil || len(rows) == 0 {
		return err
	}
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.finance_charge_status', 'on', true)"); err != nil {
		return err
	}
	for _, r := range rows {
		if _, err := db.Exec(ctx, `UPDATE finance_charges SET status = 'cancelamento_pendente', cancellation_attempts = 0,
			cancellation_next_attempt_at = now(), cancellation_error_code = NULL, updated_at = now()
			WHERE firm_id = ? AND id = ?`, firmID, r.ID); err != nil {
			return err
		}
	}

	return nil
}
