package crmcontacts

import (
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// checkConsentFields requires the channel a consent was given on and the
// address a newsletter consent authorizes.
func checkConsentFields(form NewContact, consents crmcapture.Consents) error {
	if (consents.SensitiveData || consents.Newsletter) && form.Channel == "" {
		return httperr.Field("channel", "Informe o canal em que a autorização foi dada.")
	}

	if consents.Newsletter && form.Email == "" {
		return httperr.Field("email", "Informe o e-mail autorizado para receber novidades.")
	}

	return nil
}
