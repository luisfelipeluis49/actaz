// Package models defines domain models.
package models

import (
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
)

// Obligation kinds stored in `document_obligations.kind`.
const (
	KindVencimentoDocumento = "vencimento_documento"
	KindRenovacaoContrato   = "renovacao_contrato"
	KindValidadeProcuracao  = "validade_procuracao"
	KindValidadeCertidao    = "validade_certidao"
	KindObrigacaoPagamento  = "obrigacao_pagamento"
	KindObrigacaoEntrega    = "obrigacao_entrega"
	KindOutro               = "outro"
)

// ObligationKinds lists all valid obligation kinds.
var ObligationKinds = []string{
	KindVencimentoDocumento,
	KindRenovacaoContrato,
	KindValidadeProcuracao,
	KindValidadeCertidao,
	KindObrigacaoPagamento,
	KindObrigacaoEntrega,
	KindOutro,
}

// Obligation statuses stored in `document_obligations.status`.
const (
	ObligationStatusAberta    = "aberta"
	ObligationStatusCumprida  = "cumprida"
	ObligationStatusRenovada  = "renovada"
	ObligationStatusCancelada = "cancelada"
)

// Recurrence kinds stored in `document_obligations.recurrence_kind`.
const (
	RecurrenceNone       = "none"
	RecurrenceMonthly    = "monthly"
	RecurrenceYearly     = "yearly"
	RecurrenceCustomDays = "custom_days"
)

const (
	// DefaultLeadDays is the default comma-separated alert lead times (days).
	DefaultLeadDays = "30,15,7,1"
	// MaxSnoozeDays is the maximum days one snooze can defer alerts (ADR 0067).
	MaxSnoozeDays = 14
	// MaxSnoozes is the maximum times an obligation can be snoozed (ADR 0067).
	MaxSnoozes = 3
	// PermissionManageObligations gates creating, closing, snoozing, and reassigning obligations.
	PermissionManageObligations = "vencimentos.gerir"
)

// DocumentObligation tracks a document or contract expiration or obligation (#68, ADR 0067).
type DocumentObligation struct {
	ID                     int64                    `json:"id"`
	FirmID                 int64                    `json:"firm_id"`
	Kind                   string                   `json:"kind"`
	TitleEncrypted         crypt.Encrypted[string]  `json:"-"`
	NotesEncrypted         *crypt.Encrypted[string] `json:"-"`
	LegalCaseID            *int64                   `json:"legal_case_id"`
	ContactID              *int64                   `json:"contact_id"`
	VaultDocumentID        *int64                   `json:"vault_document_id"`
	DueOn                  date.Date                `json:"due_on"`
	SeriesStartOn          date.Date                `json:"series_start_on"`
	OccurrenceIndex        int32                    `json:"occurrence_index" db:",default"`
	RecurrenceKind         string                   `json:"recurrence_kind" db:",default"`
	RecurrenceIntervalDays *int32                   `json:"recurrence_interval_days"`
	RecurrenceEndsOn       *date.Date               `json:"recurrence_ends_on"`
	LeadDays               string                   `json:"lead_days" db:",default"`
	ResponsibleUserID      *int64                   `json:"responsible_user_id"`
	Status                 string                   `json:"status" db:",default"`
	SnoozedUntil           *date.Date               `json:"snoozed_until"`
	SnoozeCount            int32                    `json:"snooze_count" db:",default"`
	RenewedFromID          *int64                   `json:"renewed_from_id"`
	ClosedAt               *time.Time               `json:"closed_at"`
	ClosedByUserID         *int64                   `json:"closed_by_user_id"`
	CreatedByUserID        *int64                   `json:"created_by_user_id"`
	UpdatedByUserID        *int64                   `json:"updated_by_user_id"`
	Revision               int64                    `json:"revision" db:",default"`
	CreatedAt              time.Time                `json:"created_at"`
	UpdatedAt              time.Time                `json:"updated_at"`
}

// TableName is `document_obligations`.
func (DocumentObligation) TableName() string { return "document_obligations" }

// IsOpen reports whether the obligation is still open.
func (o DocumentObligation) IsOpen() bool {
	return o.Status == ObligationStatusAberta
}
