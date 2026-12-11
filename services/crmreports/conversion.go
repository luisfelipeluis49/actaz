// Package crmreports computes the CRM management report.
package crmreports

// ConversionBp is won/(won+lost) in basis points, half up; nil until an
// opportunity has an outcome.
func ConversionBp(won, lost int64) *int64 {
	decided := won + lost
	if decided <= 0 {
		return nil
	}

	rate := (2*won*10_000 + decided) / (2 * decided)

	return &rate
}
