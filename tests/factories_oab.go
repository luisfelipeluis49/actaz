package tests

import "github.com/luisfelipeluis49/actaz/models"

// OAB registers an active OAB registration of the member, as the principal one.
func (m *Member) OAB(number, state string) models.MemberOABRegistration {
	m.Firm.T.Helper()

	row := models.MemberOABRegistration{
		FirmID: m.Firm.Model.ID, UserID: m.User.ID, Number: number, State: state, Kind: models.OABPrincipal, Active: true,
	}

	return *Insert(m.Firm.T, m.Firm.Client, &row)
}
