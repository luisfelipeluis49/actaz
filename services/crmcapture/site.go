package crmcapture

import (
	"context"

	"github.com/luisfelipeluis49/actaz/support/siteintake"
)

// SiteCapturer adapts Capture to the public website's siteintake.Capturer seam.
type SiteCapturer struct{}

// Capture forwards a public website submission into the unified CRM capture pipeline.
func (SiteCapturer) Capture(ctx context.Context, firmID int64, channel string, s siteintake.Sender, p siteintake.Payload) error {
	sender := Sender{Name: s.Name, Email: s.Email, Phone: s.Phone, IPAddress: s.IPAddress, UserAgent: s.UserAgent}
	payload := Payload{
		EntryPoint: p.EntryPoint, PracticeArea: p.PracticeArea, Subject: p.Subject, Description: p.Description,
		PrivacyAcknowledged: p.PrivacyAcknowledged, NeedsHumanReply: p.NeedsHumanReply,
		Consents: Consents{
			SensitiveData: p.Consents.SensitiveData, Newsletter: p.Consents.Newsletter, TextVersion: p.Consents.TextVersion,
		},
	}
	_, err := Capture(ctx, firmID, Channel(channel), sender, payload)

	return err
}
