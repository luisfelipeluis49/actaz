// Package crmdates holds the deterministic date rules of the CRM: follow-up
// reminders (rule 7) and proposal validity (CC arts. 427 and 428, art. 132).
package crmdates

import (
	"errors"
	"time"

	"github.com/luisfelipeluis49/actaz/support/businessday"
)

// MaxValidityDays is the longest proposal validity.
const MaxValidityDays = 3650

// ValidityMessage is the field message the proposal form shows.
const ValidityMessage = "Informe a validade entre 1 e 3.650 dias."

// ErrValidity is returned for a validity outside 1 to 3650 days.
var ErrValidity = errors.New("validity outside 1 to 3650 days")

// followUpOffsets are the D+2, D+7 and D+15 reminders of CRM rule 7 (CED arts.
// 39 and 40; Provimento 205/2021 arts. 1 and 3; EOAB art. 34, IV).
var followUpOffsets = [3]int{2, 7, 15}

// FollowUpDates returns the three reminder dates of a request made on
// requestedOn, each moved to the next business day.
func FollowUpDates(requestedOn time.Time) [3]time.Time {
	var dates [3]time.Time
	for i, days := range followUpOffsets {
		dates[i] = businessday.OnOrAfter(requestedOn.AddDate(0, 0, days))
	}

	return dates
}

// ValidUntil is the last day a proposal sent on sentOn is valid: sentOn plus
// days, moved to the next business day when it lands on a weekend or national
// holiday (CC art. 132, §1).
func ValidUntil(sentOn time.Time, days int) (time.Time, error) {
	if days < 1 || days > MaxValidityDays {
		return time.Time{}, ErrValidity
	}

	return businessday.OnOrAfter(sentOn.AddDate(0, 0, days)), nil
}
