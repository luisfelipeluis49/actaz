// Package crmreports holds the pure calculations of the CRM management report.
// So far that is the conversion rate; the report queries come with the reports
// slice of the port.
package crmreports

// ConversionBp is won/(won+lost) in basis points, half up; nil until an
// opportunity has an outcome. Counts cannot be negative, so a negative input
// is a caller bug and also gives nil rather than a rate outside 0 to 10000.
func ConversionBp(won, lost int64) *int64 {
	decided := won + lost
	if won < 0 || lost < 0 || decided <= 0 {
		return nil
	}

	rate := (2*won*10_000 + decided) / (2 * decided)

	return &rate
}
