// Package payments implements payment provider connections, charges, and webhook settlement.
package payments

import (
	"context"
	"fmt"
	"sync"

	"github.com/luisfelipeluis49/actaz/services/finance"
)

func init() {
	finance.RegisterTitleHooks(finance.TitleHooks{
		OnCancel: CancelTitleChargesTx,
	})
}

// Credentials holds the encrypted provider API key and environment.
type Credentials struct {
	APIKey      string `json:"api_key"`
	Environment string `json:"environment"`
}

// Payer holds the payer name and CPF/CNPJ.
type Payer struct {
	Name     string `json:"name"`
	Document string `json:"document"`
}

// NewCharge is the payload sent to a PaymentProvider.
type NewCharge struct {
	LocalChargeID      int64
	ExternalReference  string
	TitleID            int64
	AmountCents        int64
	DueOn              string
	Kind               string
	Description        string
	MultaBps           int32
	InterestMonthlyBps int32
	Payer              Payer
}

// ProviderCharge is a charge returned by a PaymentProvider.
type ProviderCharge struct {
	ID                string
	ExternalReference *string
	Status            string
	Currency          string
	AmountCents       int64
	NetCents          *int64
	PaymentID         *string
	PaidOn            *string
}

// PaymentProvider abstracts Asaas / fake test provider.
type PaymentProvider interface {
	CreateCharge(ctx context.Context, creds Credentials, charge NewCharge) (ProviderCharge, error)
	FindChargeByReference(ctx context.Context, creds Credentials, externalRef string) (*ProviderCharge, error)
	GetCharge(ctx context.Context, creds Credentials, providerChargeID string) (ProviderCharge, error)
}

// Connection is a firm's payment provider connection.
type Connection struct {
	ID                  int64  `db:"id"`
	PublicID            string `db:"public_id"`
	FirmID              int64  `db:"firm_id"`
	Provider            string `db:"provider"`
	Environment         string `db:"environment"`
	CredentialsEnc      string `db:"credentials_encrypted"`
	WebhookTokenEnc     string `db:"webhook_token_encrypted"`
	SettlementAccountID int64  `db:"settlement_account_id"`
	CredentialVersion   int64  `db:"credential_version"`
	Status              string `db:"status"`
}

// FakeProvider is an in-memory PaymentProvider for tests.
type FakeProvider struct {
	mu       sync.Mutex
	Charges  []ProviderCharge
	Requests []NewCharge
}

// CreateCharge records and returns a synthetic provider charge.
func (f *FakeProvider) CreateCharge(_ context.Context, _ Credentials, charge NewCharge) (ProviderCharge, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	for i, req := range f.Requests {
		if req.LocalChargeID == charge.LocalChargeID {
			return f.Charges[i], nil
		}
	}
	id := fmt.Sprintf("fake-%d", len(f.Charges)+1)
	ext := charge.ExternalReference
	res := ProviderCharge{
		ID: id, ExternalReference: &ext, Status: "PENDING", Currency: "BRL",
		AmountCents: charge.AmountCents, PaymentID: &id,
	}
	f.Requests = append(f.Requests, charge)
	f.Charges = append(f.Charges, res)

	return res, nil
}

// FindChargeByReference returns the charge matching externalRef if present.
func (f *FakeProvider) FindChargeByReference(_ context.Context, _ Credentials, externalRef string) (*ProviderCharge, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	for i, req := range f.Requests {
		if req.ExternalReference == externalRef {
			c := f.Charges[i]
			return &c, nil
		}
	}

	return nil, nil
}

// GetCharge returns the charge matching providerChargeID.
func (f *FakeProvider) GetCharge(_ context.Context, _ Credentials, providerChargeID string) (ProviderCharge, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	for _, c := range f.Charges {
		if c.ID == providerChargeID {
			return c, nil
		}
	}

	return ProviderCharge{}, fmt.Errorf("fake charge %s not found", providerChargeID)
}

// SetReceived updates a fake charge to RECEIVED for tests.
func (f *FakeProvider) SetReceived(providerChargeID, paymentID, paidOn string, netCents int64) {
	f.mu.Lock()
	defer f.mu.Unlock()
	for i := range f.Charges {
		if f.Charges[i].ID == providerChargeID {
			f.Charges[i].Status = "RECEIVED"
			f.Charges[i].NetCents = &netCents
			f.Charges[i].PaymentID = &paymentID
			f.Charges[i].PaidOn = &paidOn
		}
	}
}
