package crmcapture

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"strconv"
	"strings"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// replay answers a repeated external ID with the original outcome, so a
// provider retry never creates a second lead.
func (r *run) replay() (Outcome, bool, error) {
	id := trimmed(r.payload.ExternalID)
	if id == "" {
		return Outcome{}, false, nil
	}

	entry, err := model.Query[models.ChannelCaptureEntry]().WhereEq("firm_id", r.firmID).
		WhereEq("channel", string(r.channel)).WhereEq("external_id", id).First(r.ctx)
	if err != nil {
		return Outcome{}, false, ignoreMissing(err)
	}

	state, err := LoadConsentState(r.ctx, r.firmID, entry.ContactID)

	return outcomeOf(entry, state), err == nil, err
}

func outcomeOf(entry models.ChannelCaptureEntry, state ConsentState) Outcome {
	out := Outcome{
		EntryID: entry.ID, ContactID: entry.ContactID, InteractionID: entry.InteractionID,
		PotentialDuplicate: entry.PotentialDuplicate, DuplicateCandidateIDs: entry.DuplicateCandidateID.V, ConsentState: state,
	}
	if entry.MatchedBy != nil {
		by := MatchedBy(*entry.MatchedBy)
		out.MatchedBy = &by
	}

	return out
}

// overCap claims a slot in the source's and the firm's hourly caps before any
// matching, so a refusal never tells whether a contact exists. Known WhatsApp
// contacts are not new intake.
func (r *run) overCap() (bool, error) {
	if !r.channel.isPublic() || (r.channel == Whatsapp && r.sender.ContactID != nil) {
		return false, nil
	}

	source, firm := orDefault(r.payload.HourlyContactCap, DefaultHourlyContactCap), orDefault(r.payload.FirmHourlyCap, DefaultFirmHourlyCap)
	allowed, err := r.claim(r.sourceKey(), source)
	if err != nil || !allowed {
		return true, err
	}

	allowed, err = r.claim("__firm__", firm)

	return !allowed, err
}

func orDefault(value, fallback int) int {
	if value == 0 {
		return fallback
	}

	return value
}

// sourceKey hashes the sender's address or phone with the firm, so the cap
// table holds no raw identifier.
func (r *run) sourceKey() string {
	if ip := trimmed(r.sender.IPAddress); ip != "" {
		return "ip:" + digest(r.firmID, "ip", ip)
	}

	if phone := trimmed(r.sender.Phone); phone != "" {
		return "sender:" + digest(r.firmID, "phone", phone)
	}

	return "anon"
}

func digest(firmID int64, kind, value string) string {
	sum := sha256.Sum256([]byte(strings.Join([]string{strconv.FormatInt(firmID, 10), kind, value}, ":")))

	return hex.EncodeToString(sum[:])
}

const claimSQL = `INSERT INTO channel_capture_hourly_caps (firm_id, channel, source_key, window_hour, created_count)
	SELECT ?, ?::text, ?::text, ?, 1 WHERE ? > 0
	ON CONFLICT (firm_id, channel, source_key, window_hour)
	DO UPDATE SET created_count = channel_capture_hourly_caps.created_count + 1
	WHERE channel_capture_hourly_caps.created_count < ?
	RETURNING created_count`

// claim atomically takes one slot of the hour; false at or over the cap.
func (r *run) claim(sourceKey string, limit int) (bool, error) {
	if limit <= 0 {
		return false, nil
	}

	hour := r.now.UTC().Truncate(3600 * 1e9)
	rows, err := db.Select[int](r.ctx, claimSQL, r.firmID, string(r.channel), sourceKey, hour, limit, limit)

	return len(rows) > 0, err
}

// ignoreMissing turns "no row" into success: the caller tests found separately.
func ignoreMissing(err error) error {
	if errors.As(err, new(*db.NotFoundError)) {
		return nil
	}

	return err
}
