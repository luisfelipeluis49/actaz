// Package portal implements client-portal passwordless authentication,
// session management, curated case visibility, auditing, retention sweep,
// and key rotation (#62, ADR 0058).
package portal

import (
	"time"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/portalmail"
)

// Portal authentication and retention constants.
const (
	CookieName           = "actaz_portal_session"
	TokenTTL             = 15 * time.Minute
	SessionIdle          = 30 * time.Minute
	SessionMax           = 8 * time.Hour
	MaxOTPAttempts       = 5
	LoginCooldown        = 60 * time.Second
	MaxLoginPerHour      = 5
	PrivacyNoticeVersion = "2026-12-06"
)

// AuthenticatedClient holds the resolved firm, contact, access, and session.
type AuthenticatedClient struct {
	Firm    models.Firm
	Contact models.Contact
	Access  models.PortalAccess
	Session models.PortalSession
}

// Mailer aliases portalmail.Mailer.
type Mailer = portalmail.Mailer

// LoginCodeMail aliases portalmail.LoginCodeMail.
type LoginCodeMail = portalmail.LoginCodeMail

// DocumentRequestMail aliases portalmail.DocumentRequestMail.
type DocumentRequestMail = portalmail.DocumentRequestMail
