package crmcapture

import (
	"context"
	"slices"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/consent"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// PracticeAreas are the areas a matter may have.
var PracticeAreas = []string{"civel", "trabalhista", "previdenciario", "criminal", "familia", "tributario", "empresarial", "consumidor", "outro"}

// saoPaulo is the firm's civil-date zone: a request just before midnight
// counts for that day.
var saoPaulo = mustZone()

func mustZone() *time.Location {
	zone, err := time.LoadLocation("America/Sao_Paulo")
	if err != nil {
		panic("crmcapture: time zone data is missing: " + err.Error())
	}

	return zone
}

// run is one capture in flight.
type run struct {
	ctx         context.Context
	firmID      int64
	channel     Channel
	sender      Sender
	payload     Payload
	now         time.Time
	requestedOn time.Time
}

// Capture runs the unified pipeline in one transaction: replay of an external
// ID, hourly cap, matching, contact creation or interaction, consent evidence
// and the inbox entry.
func Capture(ctx context.Context, firmID int64, channel Channel, sender Sender, payload Payload) (Outcome, error) {
	if err := checkInput(payload); err != nil {
		return Outcome{}, err
	}

	now := date.Now(ctx)
	local := now.In(saoPaulo)
	r := run{ctx, firmID, channel, sender, payload, now, time.Date(local.Year(), local.Month(), local.Day(), 0, 0, 0, 0, time.UTC)}

	return db.TransactionValue(ctx, func(ctx context.Context) (Outcome, error) {
		r.ctx = ctx

		return r.inTransaction()
	})
}

// checkInput refuses a consent shown with an outdated text and an unknown area.
func checkInput(p Payload) error {
	if (p.Consents.SensitiveData || p.Consents.Newsletter) && p.Consents.TextVersion != consent.Current().Version {
		return httperr.Field("consent_text_version", "Atualize a página e confira o novo texto de autorização antes de enviar.")
	}

	if p.PracticeArea != "" && !slices.Contains(PracticeAreas, p.PracticeArea) {
		return httperr.Field("practice_area", "Selecione uma área do assunto válida.")
	}

	return nil
}

func (r *run) area() models.PracticeArea {
	if r.payload.PracticeArea == "" {
		return models.AreaOutro
	}

	return models.PracticeArea(r.payload.PracticeArea)
}

func (r *run) inTransaction() (Outcome, error) {
	if err := crmfunnel.LockFunnel(r.ctx, r.firmID); err != nil {
		return Outcome{}, err
	}

	if replay, found, err := r.replay(); err != nil || found {
		return replay, err
	}

	if dropped, err := r.overCap(); err != nil || dropped {
		return Outcome{DroppedByCap: dropped}, err
	}

	return r.capture()
}

// verified says whether the sender proved the identifier, which allows
// attaching to an existing contact.
func (r *run) verified() bool {
	switch r.channel {
	case ClientPortal:
		return true
	case Manual:
		return r.payload.ActorUserID != nil
	}

	return r.sender.EmailVerified || r.sender.PhoneVerified
}

func trimmed(text string) string { return strings.TrimSpace(text) }
