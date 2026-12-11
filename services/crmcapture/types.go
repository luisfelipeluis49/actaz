// Package crmcapture is the one pipeline every channel (manual triage, site
// form, site chatbot, WhatsApp, client portal) uses to turn a message into a
// lead, an interaction and consent evidence.
package crmcapture

// Channel is where a capture came from.
type Channel string

// The five capture channels.
const (
	Manual         Channel = "manual"
	WebsiteForm    Channel = "website_form"
	WebsiteChatbot Channel = "website_chatbot"
	Whatsapp       Channel = "whatsapp"
	ClientPortal   Channel = "client_portal"
)

// Default hourly caps per source and per firm on public channels.
const (
	DefaultHourlyContactCap = 30
	DefaultFirmHourlyCap    = 500
)

func (c Channel) matchesOpenLeadsOnly() bool { return c == Manual }

func (c Channel) isPublic() bool {
	return c == WebsiteForm || c == WebsiteChatbot || c == Whatsapp
}

// MatchedBy is the identifier that matched an existing contact.
type MatchedBy string

// The identifiers, in priority order (ContactID is the portal's known contact).
const (
	ByEmail     MatchedBy = "email"
	ByPhone     MatchedBy = "phone"
	ByDocument  MatchedBy = "document"
	ByContactID MatchedBy = "contact_id"
)

// Sender is who wrote. A verified identifier may attach to an existing contact;
// an unverified one never does, it only flags a possible duplicate.
type Sender struct {
	ContactID     *int64
	Name          string
	Email         string
	EmailVerified bool
	Phone         string
	PhoneVerified bool
	Document      string
	IPAddress     string
	UserAgent     string
}

// Consents are the LGPD authorizations the lead ticked, with the text version
// shown to them.
type Consents struct {
	SensitiveData bool
	Newsletter    bool
	TextVersion   string
}

// Payload is what was written and the capture options.
type Payload struct {
	EntryPoint             string
	ExternalID             string
	PracticeArea           string
	Subject                string
	Description            string
	InteractionKind        string
	SkipInteractionOnMatch bool
	PrivacyAcknowledged    bool
	Consents               Consents
	ConsentChannel         string
	ActorUserID            *int64
	WhatsappThreadID       *int64
	WhatsappOptIn          *bool
	PortalRequirementID    *int64
	NeedsHumanReply        bool
	HourlyContactCap       int
	FirmHourlyCap          int
}

// ConsentState is what the contact has agreed to now.
type ConsentState struct {
	PrivacyAcknowledged  bool
	ServiceSensitiveData bool
	Newsletter           bool
	WhatsappMessaging    *bool
}

// Outcome is the result of one capture. DroppedByCap means a public channel
// exceeded its hourly cap: the caller answers as if it succeeded.
type Outcome struct {
	EntryID               int64
	ContactID             int64
	InteractionID         *int64
	CreatedContact        bool
	DroppedByCap          bool
	MatchedBy             *MatchedBy
	PotentialDuplicate    bool
	DuplicateCandidateIDs []int64
	ConsentState          ConsentState
}
