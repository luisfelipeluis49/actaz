package crmcapture

import (
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// resolved is the contact a capture ended on.
type resolved struct {
	contact       models.Contact
	created       bool
	interactionID *int64
	matchedBy     *MatchedBy
	duplicate     bool
	candidates    []int64
}

// capture matches or creates the contact, records consent evidence and the
// inbox entry.
func (r *run) capture() (Outcome, error) {
	if err := r.checkPublicConsentContact(); err != nil {
		return Outcome{}, err
	}

	res, err := r.resolveContact()
	if err != nil {
		return Outcome{}, err
	}

	entry, err := r.recordEntry(res)
	if err != nil {
		return Outcome{}, err
	}

	state, err := LoadConsentState(r.ctx, r.firmID, res.contact.ID)

	return res.outcome(entry.ID, state), err
}

func (res resolved) outcome(entryID int64, state ConsentState) Outcome {
	return Outcome{
		EntryID: entryID, ContactID: res.contact.ID, InteractionID: res.interactionID, CreatedContact: res.created,
		MatchedBy: res.matchedBy, PotentialDuplicate: res.duplicate, DuplicateCandidateIDs: res.candidates, ConsentState: state,
	}
}

// resolveContact ends on a contact (matched or new) with its consent evidence.
func (r *run) resolveContact() (resolved, error) {
	hit, err := r.findMatch()
	if err != nil {
		return resolved{}, err
	}

	res, err := r.attachOrCreate(hit)
	if err != nil {
		return resolved{}, err
	}

	return res, r.recordConsents(res.contact)
}

func (r *run) findMatch() (*matchResult, error) {
	if r.channel != ClientPortal {
		return findMatches(r.ctx, r.firmID, r.sender, r.channel.matchesOpenLeadsOnly(), r.verified())
	}

	if r.sender.ContactID == nil {
		return nil, httperr.NotFound()
	}

	_, err := model.Query[models.Contact]().WhereEq("firm_id", r.firmID).WhereEq("id", *r.sender.ContactID).
		WhereNull("anonymized_at").LockForUpdate().First(r.ctx)
	if err != nil {
		return nil, httperr.NotFound()
	}

	return &matchResult{PrimaryID: *r.sender.ContactID, By: ByContactID}, nil
}

// attachOrCreate attaches a verified sender to the matched contact; otherwise
// it opens a new lead and, for an unverified hit, flags the duplicate.
func (r *run) attachOrCreate(hit *matchResult) (resolved, error) {
	if hit != nil && r.verified() {
		return r.attach(*hit)
	}

	res := resolved{}
	if hit != nil {
		res.duplicate, res.candidates = true, hit.CandidateIDs
	}

	return r.create(res)
}

func (r *run) consentChannel() string {
	if r.payload.ConsentChannel != "" {
		return r.payload.ConsentChannel
	}

	return string(r.channel)
}
